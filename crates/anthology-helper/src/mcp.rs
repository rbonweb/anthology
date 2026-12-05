//! The MCP subset a helper job may see.
//!
//! A job gets only the servers its brief names, copied from the user's own Claude Code config
//! (user scope, then the repo's local scope). The repo's `.mcp.json` is never read: a cloned repo
//! must not choose which servers a job runs. A server that signs in through OAuth is copied as
//! `type` and `url` only, so no login detail leaves the user's config.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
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

/// Parses `server/tool`; each part is `[A-Za-z0-9_-]+`.
pub fn parse_tool(s: &str) -> Result<McpTool, String> {
    match s.split_once('/') {
        Some((server, tool)) if is_name(server) && is_name(tool) => Ok(McpTool {
            server: server.to_string(),
            tool: tool.to_string(),
        }),
        _ => Err(format!(
            "{} is not a server/tool name (letters, digits, _ and -)",
            s.escape_debug()
        )),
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

/// The named servers from the user's Claude Code config: user scope first, then
/// `projects[<repo>].mcpServers`. Never the repo's `.mcp.json`. A name in neither scope is an
/// error. An OAuth entry is reduced to `type` and `url`; every other entry is kept whole.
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
        let found = user
            .and_then(|m| m.get(name))
            .or_else(|| local.and_then(|m| m.get(name)));
        let Some((found, entry)) = found.and_then(|f| Some((f, f.as_object()?))) else {
            return Err(format!(
                "{} is not a user or local MCP server",
                name.escape_debug()
            ));
        };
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
pub fn write_subset(run_dir: &Path, servers: &Map) -> io::Result<PathBuf> {
    let mut top = Map::new();
    top.insert("mcpServers".to_string(), Value::Object(servers.clone()));
    let text = json::dumps(&Value::Object(top), &json::COMPACT_SORTED);
    let path = run_dir.join("mcp.json");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)?;
    // A file that was already there keeps its old mode: tighten it before any secret goes in.
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())?;
    Ok(path)
}
