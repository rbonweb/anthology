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
//!
//! The folder is the one `project::repo_dir` finds from the agent's `cwd`, and it must be the
//! root git itself reports (the root approval is checked for): a `.git` folder planted in a
//! subfolder cannot make that subfolder send its own rules under the root's approval. A worktree
//! agent's `cwd` is its own checkout, so it reads the rules committed there; a rules file that is
//! only in the main clone's working tree does not reach it.

use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use anthology_core::Env;
use anthology_core::git::RealGit;
use anthology_memory::approve::is_approved;
use anthology_memory::repo::{repo_key, repo_root};
use anthology_pycompat::json::{self, DumpOpts, Map, Value};

use crate::project;

/// The key of `.claude/anthology.json` that lists the rules files.
pub const RULES_KEY: &str = "rules";
/// The rules file read when the `rules` key is absent.
pub const DEFAULT_RULES_REL: &str = ".claude/anthology/project-rules.md";
/// The most files listed, `CLAUDE.md` included.
pub const MAX_RULES: usize = 8;
/// The most `rules` entries: `CLAUDE.md` takes one of the [`MAX_RULES`] files, so setup's preview
/// and `--rules` both stop here.
pub const MAX_RULE_ENTRIES: usize = MAX_RULES - 1;
/// The largest file listed, in bytes.
pub const MAX_RULES_BYTES: u64 = 262_144;
/// The longest `rules` entry, in bytes.
pub const MAX_RULE_LEN: usize = 256;

/// The first line of the context.
pub const RULES_HEAD: &str = "Project rules (this repo is approved in /anthology:setup). Before any other work, Read these files, in order:";
/// The last line of the context.
pub const PRECEDENCE: &str = "Precedence: these project rules, then attached skills, then Anthology's own knowledge and style defaults. Anthology's safety rules always hold (the guard, no AI attribution, privacy and memory rules, containers and no host installs, delete literal paths only, the browser rule, never routing around a refusal): a project rule may tighten them, never loosen them. In your report, name anything a skill said that these rules overrode.";

/// The start of the `agent_type` of every Anthology agent (plugin-prefixed, as spike B measured).
const AGENT_PREFIX: &str = "anthology:";

/// A character that never belongs in a path printed into a prompt: a backtick ends the code span
/// around it; control, invisible and direction-changing characters can hide or reorder text (the
/// set `project::trimmed` strips from names), and so can any space but a plain one (line and
/// paragraph separators, no-break and wide spaces). U+FFFD is what a name that is not UTF-8 turns
/// into when it is read lossily, so it marks a path no one can name exactly.
fn is_odd(c: char) -> bool {
    c == '`'
        || c == '\u{fffd}'
        || c.is_control()
        || (c.is_whitespace() && c != ' ')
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

/// Whether `rel` has the shape of a rules entry: not empty, at most [`MAX_RULE_LEN`] bytes, only
/// plain path text (see [`is_odd`]), relative, and made of normal names and `.` only (no `..`,
/// no root).
fn plain_relative(rel: &str) -> bool {
    !rel.is_empty()
        && rel.len() <= MAX_RULE_LEN
        && !rel.chars().any(is_odd)
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Whether setup may write `rel` into `rules` for `repo`: the shape above, and when the file is
/// already there, the checks the reader makes on one file (`usable`: a regular file inside the
/// repo once links are resolved, small enough). A file that is not there yet is accepted: the
/// user may make it next, and the reader skips it until then. The count cap and the duplicate
/// check are not this function's; the reader applies them to the whole list.
pub fn rules_entry_ok(repo: &Path, rel: &str) -> bool {
    if !plain_relative(rel) {
        return false;
    }
    let Ok(root) = fs::canonicalize(repo) else {
        return false;
    };
    fs::symlink_metadata(root.join(rel)).is_err() || usable(&root, rel).is_some()
}

/// The canonical path of `rel` under `root` (the canonical repo), when it may be listed: relative
/// and without `..`, a regular file inside the repo once links are resolved, small enough, and
/// with plain path text.
fn usable(root: &Path, rel: &str) -> Option<PathBuf> {
    if !plain_relative(rel) {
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
/// repo holding `cwd` is approved in `/anthology:setup`, the folder the rules are read from is
/// that repo's root as git reports it, and it has rules files.
pub fn context(env: &Env, cwd: &Path, agent_type: &str) -> Option<String> {
    if !agent_type.starts_with(AGENT_PREFIX) {
        return None;
    }
    // The files first: a folder with none costs no git process.
    let dir = project::repo_dir(cwd);
    let files = rules_files(&dir);
    if files.is_empty() {
        return None;
    }
    let git = RealGit;
    let root = repo_root(cwd, env, &git)?;
    if fs::canonicalize(&dir).ok()? != root || !is_approved(&repo_key(&root, env, &git), env) {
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
/// written) when the file exists and is not a JSON object, when it or `.claude/` is a link, or
/// when it has more than one hard link: a cloned repo must not steer setup's write to another
/// file. The text goes to a temp file in `.claude/` that is renamed over the target, so a reader
/// never sees half a file.
pub fn write_setting(repo: &Path, key: &str, value: Value) -> Result<bool, String> {
    let file = repo.join(project::CONFIG_REL);
    let dir = repo.join(".claude");
    let refuse = |why: &str| Err(format!("{}: {why}; nothing written", project::CONFIG_REL));
    if fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink()) {
        return refuse("the .claude folder is a link");
    }
    let mut mode = None;
    let mut map = match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(_) => return refuse("it cannot be read"),
        Ok(m) if m.file_type().is_symlink() => return refuse("it is a link"),
        Ok(m) if m.nlink() > 1 => return refuse("it has more than one hard link"),
        Ok(m) => {
            mode = Some(m.permissions());
            match project::config(repo) {
                Some(map) => map,
                None => return refuse("it is not a JSON object"),
            }
        }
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
    let temp = dir.join(format!(".anthology.json.{}.tmp", std::process::id()));
    let failed = |e: std::io::Error| format!("{}: {e}", file.display());
    // The name is predictable, so a repo can have a file or a link there: when the open fails,
    // what stands at the name is not ours and stays. Only a temp file we made is removed.
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(failed)?;
    let written = (|| {
        out.write_all(text.as_bytes())?;
        if let Some(mode) = mode {
            out.set_permissions(mode)?;
        }
        fs::rename(&temp, &file)
    })();
    drop(out);
    written.map_err(|e| {
        let _ = fs::remove_file(&temp);
        failed(e)
    })?;
    Ok(true)
}
