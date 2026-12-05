//! The MCP subset a helper job may see.
//!
//! A job gets only the servers its brief names, copied from the user's own Claude Code config
//! (user scope, then the repo's local scope). The repo's `.mcp.json` is never read: a cloned repo
//! must not choose which servers a job runs. A server that signs in through OAuth is copied as
//! `type` and `url` only, so no login detail leaves the user's config.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anthology_core::{Env, paths};
use anthology_pycompat::json::{self, Map, Value};

/// One MCP tool a job may call: `mcp__<server>__<tool>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpTool {
    pub server: String,
    pub tool: String,
}

impl McpTool {
    /// The permission rule that allows exactly this tool.
    pub fn rule(&self) -> String {
        format!("mcp__{}__{}", self.server, self.tool)
    }
}

fn is_name(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The built-in server Claude Code names `ide`; a user server of that name would be
/// indistinguishable from it in a rule.
const RESERVED_SERVER: &str = "ide";

/// Parses `server/tool`; each part is `[A-Za-z0-9_-]+`. The server name holds no `__` (it would
/// split the rule `mcp__<server>__<tool>` in two places) and is never `ide`.
pub fn parse_tool(s: &str) -> Result<McpTool, String> {
    let bad = |why: &str| {
        Err(format!(
            "{} is not a server/tool name ({why})",
            s.escape_debug()
        ))
    };
    match s.split_once('/') {
        Some((server, tool)) if is_name(server) && is_name(tool) => {
            if server.contains("__") {
                return bad("a server name has no double underscore");
            }
            if server == RESERVED_SERVER {
                return bad("ide is a built-in server");
            }
            Ok(McpTool {
                server: server.to_string(),
                tool: tool.to_string(),
            })
        }
        _ => bad("letters, digits, _ and -"),
    }
}

/// How a server entry signs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerKind {
    /// `http` or `sse` with no `headers`: the login lives in the user's Claude Code, not the entry.
    OAuth,
    /// `http` or `sse` with `headers`: the entry holds its own credentials.
    Header,
    /// A local program (`command`), or anything that is not `http` or `sse`.
    Stdio,
}

/// Classifies one server entry. A `command` always means a local program, whatever else is there.
pub fn kind(entry: &Map) -> ServerKind {
    if entry.contains_key("command") {
        return ServerKind::Stdio;
    }
    let remote = matches!(
        entry.get("type").and_then(Value::as_str),
        Some("http" | "sse")
    );
    match (remote, entry.get("headers").is_some_and(|h| !h.is_null())) {
        (true, false) => ServerKind::OAuth,
        (true, true) => ServerKind::Header,
        (false, _) => ServerKind::Stdio,
    }
}

/// `$CLAUDE_CONFIG_DIR/.claude.json` when that is set, else `$HOME/.claude.json`.
pub fn claude_json_path(env: &Env) -> PathBuf {
    match env.get_os("CLAUDE_CONFIG_DIR") {
        Some(c) if !c.is_empty() => PathBuf::from(c).join(".claude.json"),
        _ => paths::home(env).join(".claude.json"),
    }
}

fn servers_of(scope: &Value) -> Option<&Map> {
    scope.as_object()?.get("mcpServers")?.as_object()
}

/// The named servers from the user's Claude Code config: `projects[<repo>].mcpServers` (local
/// scope) and user scope `mcpServers`, local first on a clash, as Claude Code resolves it. Never
/// the repo's `.mcp.json`. A name in neither scope is an error, and so is an entry whose `type`
/// is not `stdio`, `http` or `sse`. An OAuth entry is reduced to `type` and `url`; every other
/// entry is kept whole.
pub fn subset(claude_json: &Value, repo: &Path, servers: &[String]) -> Result<Map, String> {
    let user = servers_of(claude_json);
    let local = repo
        .to_str()
        .and_then(|r| {
            claude_json
                .as_object()?
                .get("projects")?
                .as_object()?
                .get(r)
        })
        .and_then(servers_of);
    let mut out = Map::new();
    for name in servers {
        let found = local
            .and_then(|m| m.get(name))
            .or_else(|| user.and_then(|m| m.get(name)));
        let Some((found, entry)) = found.and_then(|f| Some((f, f.as_object()?))) else {
            return Err(format!(
                "{} is not a user or local MCP server",
                name.escape_debug()
            ));
        };
        if entry
            .get("type")
            .is_some_and(|t| !matches!(t.as_str(), Some("stdio" | "http" | "sse")))
        {
            return Err(format!(
                "{} has an MCP type that is not stdio, http or sse",
                name.escape_debug()
            ));
        }
        let value = if kind(entry) == ServerKind::OAuth {
            let mut slim = Map::new();
            for key in ["type", "url"] {
                if let Some(v) = entry.get(key) {
                    slim.insert(key.to_string(), v.clone());
                }
            }
            Value::Object(slim)
        } else {
            found.clone()
        };
        out.insert(name.clone(), value);
    }
    Ok(out)
}

/// Writes `<run_dir>/mcp.json` as `{"mcpServers":…}`, mode 0600 (it can hold header credentials).
/// A regular file that is already there is removed first, so the new file is created private
/// and nothing it held is kept. A symlink at that path is refused, never followed or replaced.
pub fn write_subset(run_dir: &Path, servers: &Map) -> io::Result<PathBuf> {
    let mut top = Map::new();
    top.insert("mcpServers".to_string(), Value::Object(servers.clone()));
    let text = json::dumps(&Value::Object(top), &json::COMPACT_SORTED);
    let path = run_dir.join("mcp.json");
    match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_symlink() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "mcp.json is a symlink; refusing to write through it",
            ));
        }
        Ok(_) => fs::remove_file(&path)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(text.as_bytes())?;
    Ok(path)
}
