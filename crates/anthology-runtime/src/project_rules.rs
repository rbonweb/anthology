//! Project rules: the files a repo names as its own rules, and the `SubagentStart` context that
//! sends them to every Anthology agent.
//!
//! Agent files ship inside the plugin and every project shares them, so no per-project Startup
//! line can be written into them. This hook is the one place: Claude Code hands its output to the
//! agent as extra context when the agent starts, without editing the agent. Rules count only in a
//! repo approved in `/anthology:setup` (the gate `.claude/anthology.json` itself uses), so a repo
//! you cloned cannot put text in front of your agents. The context names the files; the agent
//! reads them. Nothing from a file travels in the hook output.
//!
//! A project can tighten Anthology's safety rules and never loosen them: the context says so.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anthology_core::Env;
use anthology_pycompat::json::{self, DumpOpts, Map, Value};

use crate::project;

/// The key of `.claude/anthology.json` that lists the rules files.
pub const RULES_KEY: &str = "rules";
/// The rules file read when the `rules` key is absent.
pub const DEFAULT_RULES_REL: &str = ".claude/anthology/project-rules.md";
/// The most files listed, `CLAUDE.md` included.
pub const MAX_RULES: usize = 8;
/// The largest file listed, in bytes.
pub const MAX_RULES_BYTES: u64 = 262_144;

/// The first line of the context.
pub const RULES_HEAD: &str = "Project rules (this repo is approved in /anthology:setup). Before any other work, Read these files, in order:";
/// The last line of the context.
pub const PRECEDENCE: &str = "Precedence: these project rules, then attached skills, then Anthology's own knowledge and style defaults. Anthology's safety rules always hold (the guard, no AI attribution, privacy and memory rules, containers and no host installs, the browser rule, never routing around a refusal): a project rule may tighten them, never loosen them. In your report, name anything a skill said that these rules overrode.";

/// The start of the `agent_type` of every Anthology agent (plugin-prefixed, as spike B measured).
const AGENT_PREFIX: &str = "anthology:";

/// A character that never belongs in a path printed into a prompt: a backtick ends the code span
/// around it; control, invisible and direction-changing characters can hide or reorder text (the
/// set `project::trimmed` strips from names).
fn is_odd(c: char) -> bool {
    c == '`'
        || c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{61c}'
                | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{e0000}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}'
        )
}

/// The entries `rules` names: the default file when the key is absent, nothing when it is not an
/// array, and the strings of an array otherwise.
fn entries(repo: &Path) -> Vec<String> {
    match project::config(repo)
        .as_ref()
        .and_then(|c| c.get(RULES_KEY))
    {
        None => vec![DEFAULT_RULES_REL.to_string()],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(_) => Vec::new(),
    }
}

/// The canonical path of `rel` under `root` (the canonical repo), when it may be listed: relative
/// and without `..`, a regular file inside the repo once links are resolved, small enough, and
/// with plain path text.
fn usable(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    let plain = rel
        .components()
        .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if !plain {
        return None;
    }
    let path = fs::canonicalize(root.join(rel)).ok()?;
    if !path.starts_with(root) {
        return None;
    }
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_RULES_BYTES {
        return None;
    }
    if path.to_str()?.chars().any(is_odd) {
        return None;
    }
    Some(path)
}

/// The rules files of `repo`, as absolute canonical paths: `CLAUDE.md` when it is a regular file,
/// then each `rules` entry (an array of repo-relative paths) or, with no `rules` key, the default
/// file. An entry that is not usable is skipped; a file named twice is listed once; at most
/// [`MAX_RULES`] are kept.
pub fn rules_files(repo: &Path) -> Vec<PathBuf> {
    let Ok(root) = fs::canonicalize(repo) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = Vec::new();
    let mut seen = HashSet::new();
    let named = std::iter::once("CLAUDE.md".to_string()).chain(entries(repo));
    for rel in named {
        if files.len() >= MAX_RULES {
            break;
        }
        if let Some(path) = usable(&root, &rel)
            && seen.insert(path.clone())
        {
            files.push(path);
        }
    }
    files
}

/// What an agent started in `cwd` is told: `None` unless `agent_type` is an Anthology agent, the
/// repo holding `cwd` is approved in `/anthology:setup` and it has rules files.
pub fn context(env: &Env, cwd: &Path, agent_type: &str) -> Option<String> {
    if !agent_type.starts_with(AGENT_PREFIX) {
        return None;
    }
    // The files first: most repos have none, and approval costs git processes.
    let files = rules_files(&project::repo_dir(cwd));
    if files.is_empty() || !project::repo_approved(env, cwd) {
        return None;
    }
    let mut text = String::from(RULES_HEAD);
    for file in files {
        text.push_str(&format!("\n- `{}`", file.display()));
    }
    text.push_str("\n\n");
    text.push_str(PRECEDENCE);
    Some(text)
}

/// The hook's stdout for the hook input `stdin`: one `SubagentStart` object, or `""` when there
/// is nothing to say or the input cannot be read.
pub fn run(env: &Env, stdin: &str) -> String {
    let Some(input) = json::loads(stdin).ok().and_then(Value::into_object) else {
        return String::new();
    };
    let (Some(cwd), Some(agent_type)) = (
        input.get("cwd").and_then(Value::as_str),
        input.get("agent_type").and_then(Value::as_str),
    ) else {
        return String::new();
    };
    if !Path::new(cwd).is_absolute() {
        return String::new();
    }
    let Some(text) = context(env, Path::new(cwd), agent_type) else {
        return String::new();
    };
    let mut inner = Map::new();
    inner.insert("hookEventName".into(), Value::Str("SubagentStart".into()));
    inner.insert("additionalContext".into(), Value::Str(text));
    let mut out = Map::new();
    out.insert("hookSpecificOutput".into(), Value::Object(inner));
    json::dumps(&Value::Object(out), &json::PY_DEFAULT)
}

/// Sets `key` to `value` in `<repo>/.claude/anthology.json`, keeping the other keys and their
/// order (a new key goes last), 2-space indented with a trailing newline. Creates `.claude/` and
/// the file when they are missing. `Ok(false)` when the value is already there. `Err` (nothing
/// written) when the file exists and is not a JSON object, or when it or `.claude/` is a link:
/// a cloned repo must not steer setup's write to another file.
pub fn write_setting(repo: &Path, key: &str, value: Value) -> Result<bool, String> {
    let file = repo.join(project::CONFIG_REL);
    let dir = repo.join(".claude");
    let refuse = |why: &str| Err(format!("{}: {why}; nothing written", project::CONFIG_REL));
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return refuse("the .claude folder is a link");
    }
    let mut map = match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(_) => return refuse("it cannot be read"),
        Ok(m) if m.file_type().is_symlink() => return refuse("it is a link"),
        Ok(_) => match project::config(repo) {
            Some(map) => map,
            None => return refuse("it is not a JSON object"),
        },
    };
    if map.get(key) == Some(&value) {
        return Ok(false);
    }
    map.insert(key.to_string(), value);
    let opts = DumpOpts {
        ensure_ascii: false,
        ..json::INDENT2
    };
    let text = json::dumps(&Value::Object(map), &opts) + "\n";
    fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(true)
}
