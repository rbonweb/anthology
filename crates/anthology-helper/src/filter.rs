//! The per-job tool filter: deny first, then allow only what the job needs.
//!
//! `allowed_tools` (and the same list as `allow_rules`) names what the worker may use.
//! `disallowed_tools` names what is off whatever else says. `deny_rules` go in the run's
//! `--settings` file and hold even inside the job folder: the key folder, private folders, env
//! files, the run folder and the commands that reach the network or git.
//!
//! Measured on Claude Code 2.1.332 (Task 13 probe, fake API, no key spend):
//! - `mcp__*` in `--disallowedTools` removes every MCP tool from the session.
//! - A bare tool name in `permissions.deny` removes the tool, as the flag does.
//! - Path rules for `Glob` and `Grep` neither grant nor deny anything. `Read` rules scope all
//!   three tools. The `Glob` and `Grep` allow rules still matter: without a rule for them the
//!   tools are not in the session at all.
//! - A deny rule on a nested folder or file beats the allow rule on its parent folder, for `Read`
//!   and for `Edit` (which also covers `Write`). A `Read` deny blocks writes to that path too.
//! - `**/.env` matches only below the job folder. `//**/.env` and `//**/.env.*` match anywhere.
//!
//! A path that reaches a rule is checked first and refused, never escaped: a space, comma,
//! bracket, brace, parenthesis, `*`, `?`, backslash or control character would change what the
//! rule matches.

use std::path::{Path, PathBuf};

use crate::config::Mode;
use crate::mcp::{McpTool, parse_tool};

/// The rules for one job.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    /// `--allowedTools`.
    pub allowed_tools: Vec<String>,
    /// `--disallowedTools`.
    pub disallowed_tools: Vec<String>,
    /// `permissions.allow` in the run's settings; the same list as `allowed_tools`.
    pub allow_rules: Vec<String>,
    /// `permissions.deny` in the run's settings.
    pub deny_rules: Vec<String>,
}

/// What the filter is built from. Every folder and file is an absolute path.
#[derive(Clone, Copy, Debug)]
pub struct FilterInput<'a> {
    pub mode: Mode,
    /// The job folder: where the worker works.
    pub folder: &'a Path,
    /// Extra files the job may read but never change.
    pub inputs_dir: Option<&'a Path>,
    /// The test wrapper a write job may run. It never sits inside the job or inputs folder.
    pub wrapper: Option<&'a Path>,
    /// The MCP tools the brief names; none means every MCP tool is off.
    pub mcp_tools: &'a [McpTool],
    /// The skills the brief names; none means the Skill tool is off.
    pub skills: &'a [String],
    /// Folders the worker may never read or change.
    pub private_dirs: &'a [PathBuf],
    /// The helper's key folder.
    pub key_dir: &'a Path,
    /// The run folder (settings, MCP file, brief, log). It never sits inside the job or inputs
    /// folder. The worker may not change it, and may not read it, except for the inputs folder
    /// when that lives inside it.
    pub run_dir: &'a Path,
}

/// Tools that are off in every job: the web, sub-agents and tasks, notebooks, slash commands,
/// and the scheduling, worktree, messaging and workflow tools that are on by default.
pub const ALWAYS_OFF: [&str; 18] = [
    "WebFetch",
    "WebSearch",
    "Agent",
    "Task",
    "NotebookEdit",
    "SlashCommand",
    "CronCreate",
    "CronDelete",
    "CronList",
    "EnterWorktree",
    "ExitWorktree",
    "ListAgents",
    "Monitor",
    "ReportFindings",
    "ScheduleWakeup",
    "SendMessage",
    "TaskStop",
    "Workflow",
];

/// Tools a read job loses on top of those.
const READ_OFF: [&str; 3] = ["Bash", "Edit", "Write"];

/// Deny rules that hold for every job, inside its folder or not. The `//**` forms match an env
/// file anywhere; the `**` forms match only below the job folder. The key, private and run
/// folders are added in `build`.
const DENIED: [&str; 11] = [
    "Read(**/.env)",
    "Read(**/.env.*)",
    "Edit(**/.env)",
    "Edit(**/.env.*)",
    "Read(//**/.env)",
    "Read(//**/.env.*)",
    "Edit(//**/.env)",
    "Edit(//**/.env.*)",
    "Bash(git:*)",
    "Bash(curl:*)",
    "Bash(wget:*)",
];

/// The files in the run folder that hold settings, credentials or the job's own record. When the
/// inputs folder lives in the run folder, these are denied one by one instead of the whole folder.
const RUN_FILES: [&str; 4] = ["settings.json", "mcp.json", "log.jsonl", "brief.md"];

/// Characters that change what a rule matches, or that a rule cannot hold at all.
const RULE_CHARS: &str = "()[]{}*?\\, ";

/// The given spelling of `p`, then its canonical spelling when that differs.
fn spellings(p: &Path) -> Vec<PathBuf> {
    let mut out = vec![p.to_path_buf()];
    if let Ok(real) = p.canonicalize()
        && real != p
    {
        out.push(real);
    }
    out
}

#[cfg(test)]
fn glob_of(p: &Path) -> String {
    format!("/{}/**", p.to_string_lossy().trim_end_matches('/'))
}

/// The path rules for `p`: `//<given>/**`, and `//<canonical>/**` when the folder is reached
/// through a link and the two differ. The double slash makes the rule absolute. This does not
/// check the path; `build` does. Only the unit tests call it.
#[cfg(test)]
pub(crate) fn path_globs(p: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in spellings(p) {
        let g = glob_of(&s);
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

/// One path as the rules will hold it: absolute, UTF-8, no rule character, no `.` or `..` part.
fn check_path<'a>(what: &str, p: &'a Path) -> Result<&'a str, String> {
    let refuse = |why: String| {
        Err(format!(
            "{what} {} is refused: {why}",
            p.to_string_lossy().escape_debug()
        ))
    };
    let Some(s) = p.to_str() else {
        return refuse("it is not valid UTF-8".to_string());
    };
    if !s.starts_with('/') {
        return refuse("it is not an absolute path".to_string());
    }
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() {
        return refuse("it is the root folder".to_string());
    }
    if let Some(c) = trimmed
        .chars()
        .find(|c| c.is_control() || RULE_CHARS.contains(*c))
    {
        return refuse(format!("it holds {c:?}"));
    }
    if trimmed
        .split('/')
        .skip(1)
        .any(|part| matches!(part, "" | "." | ".."))
    {
        return refuse("it holds an empty, . or .. part".to_string());
    }
    Ok(trimmed)
}

/// The checked spellings of `p` (given, then canonical), as text without a trailing slash. The
/// canonical spelling is checked too: a link can lead to a folder with a name a rule cannot hold.
fn checked(what: &str, p: &Path) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for s in spellings(p) {
        let t = check_path(what, &s)?.to_string();
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

/// `p` with links resolved as far as the path exists; the rest is appended as written.
fn resolve(p: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut cur = p;
    loop {
        if let Ok(real) = cur.canonicalize() {
            return rest.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                cur = parent;
            }
            _ => return p.to_path_buf(),
        }
    }
}

fn is_inside(p: &Path, zone: &Path) -> bool {
    p.starts_with(zone) || resolve(p).starts_with(resolve(zone))
}

/// The name of a skill the Skill tool may run: `[A-Za-z0-9_:-]+`, so no `*` and nothing that
/// would end the rule early.
pub fn parse_skill(s: &str) -> Result<String, String> {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'-'))
    {
        Ok(s.to_string())
    } else {
        Err(format!(
            "{} is not a skill name (letters, digits, _, : and -)",
            s.escape_debug()
        ))
    }
}

fn push_unique(list: &mut Vec<String>, rule: String) {
    if !list.contains(&rule) {
        list.push(rule);
    }
}

fn push_rules(list: &mut Vec<String>, tools: &[&str], globs: &[String]) {
    for glob in globs {
        for tool in tools {
            push_unique(list, format!("{tool}({glob})"));
        }
    }
}

/// Builds the rules for one job, or says which input the rules cannot hold.
pub fn build(input: &FilterInput) -> Result<Filter, String> {
    let globs = |spelled: &[String]| -> Vec<String> {
        spelled.iter().map(|s| format!("/{s}/**")).collect()
    };
    let folder = checked("job folder", input.folder)?;
    let inputs = input
        .inputs_dir
        .map(|p| checked("inputs folder", p))
        .transpose()?;
    let wrapper = input
        .wrapper
        .map(|p| checked("test wrapper", p))
        .transpose()?;
    let key = checked("key folder", input.key_dir)?;
    let run = checked("run folder", input.run_dir)?;
    let mut private = Vec::new();
    for dir in input.private_dirs {
        private.push(checked("private folder", dir)?);
    }
    for skill in input.skills {
        parse_skill(skill)?;
    }
    for tool in input.mcp_tools {
        parse_tool(&format!("{}/{}", tool.server, tool.tool))?;
    }
    // The worker may run the wrapper and read the inputs; a wrapper or run folder inside the
    // folders it may write or read would hand it a way to change or read them.
    for (what, path) in [
        ("test wrapper", input.wrapper),
        ("run folder", Some(input.run_dir)),
    ] {
        let Some(path) = path else { continue };
        for (zone_name, zone) in [
            ("job folder", Some(input.folder)),
            ("inputs folder", input.inputs_dir),
        ] {
            if zone.is_some_and(|z| is_inside(path, z)) {
                return Err(format!(
                    "{what} {} is inside the {zone_name}",
                    path.to_string_lossy().escape_debug()
                ));
            }
        }
    }

    let mut allowed = Vec::new();
    let folder_tools: &[&str] = match input.mode {
        Mode::Write => &["Read", "Edit", "Write", "Glob", "Grep"],
        Mode::Read => &["Read", "Glob", "Grep"],
    };
    push_rules(&mut allowed, folder_tools, &globs(&folder));
    if let Some(inputs) = &inputs {
        push_rules(&mut allowed, &["Read", "Glob", "Grep"], &globs(inputs));
    }
    if let (Mode::Write, Some(wrapper)) = (input.mode, &wrapper) {
        for w in wrapper {
            push_unique(&mut allowed, format!("Bash({w})"));
            push_unique(&mut allowed, format!("Bash({w}:*)"));
        }
    }
    for skill in input.skills {
        push_unique(&mut allowed, format!("Skill({skill})"));
    }
    for tool in input.mcp_tools {
        push_unique(&mut allowed, tool.rule());
    }

    let mut disallowed: Vec<String> = ALWAYS_OFF.iter().map(|t| (*t).to_string()).collect();
    if input.mode == Mode::Read {
        for tool in READ_OFF {
            push_unique(&mut disallowed, tool.to_string());
        }
    }
    if input.skills.is_empty() {
        push_unique(&mut disallowed, "Skill".to_string());
    }
    if input.mcp_tools.is_empty() {
        push_unique(&mut disallowed, "mcp__*".to_string());
    }

    let mut deny: Vec<String> = ALWAYS_OFF.iter().map(|t| (*t).to_string()).collect();
    for dir in std::iter::once(&key).chain(&private) {
        push_rules(&mut deny, &["Read", "Edit"], &globs(dir));
    }
    if let Some(inputs) = &inputs {
        push_rules(&mut deny, &["Edit"], &globs(inputs));
    }
    if let Some(wrapper) = &wrapper {
        for w in wrapper {
            push_unique(&mut deny, format!("Edit(/{w})"));
        }
    }
    push_rules(&mut deny, &["Edit"], &globs(&run));
    let inputs_in_run = input
        .inputs_dir
        .is_some_and(|i| is_inside(i, input.run_dir));
    if inputs_in_run {
        for r in &run {
            for file in RUN_FILES {
                push_unique(&mut deny, format!("Read(/{r}/{file})"));
            }
        }
    } else {
        push_rules(&mut deny, &["Read"], &globs(&run));
    }
    for rule in DENIED {
        push_unique(&mut deny, rule.to_string());
    }

    Ok(Filter {
        allow_rules: allowed.clone(),
        allowed_tools: allowed,
        disallowed_tools: disallowed,
        deny_rules: deny,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glob(p: &Path) -> String {
        format!("/{}/**", p.display())
    }

    #[test]
    fn path_globs_gives_two_spellings_for_a_link_and_one_for_a_real_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let folder = root.join("job");
        std::fs::create_dir_all(&folder).unwrap();
        let link = root.join("l");
        std::os::unix::fs::symlink(&folder, &link).unwrap();
        let real = glob(&folder);
        assert_eq!(path_globs(&link), [glob(&link), real.clone()]);
        assert_eq!(path_globs(&folder), [real]);
        // A folder that does not exist yet has only the given spelling.
        let missing = folder.join("not-there");
        assert_eq!(path_globs(&missing), [glob(&missing)]);
        // A trailing slash does not double up.
        let slash = PathBuf::from(format!("{}/", folder.display()));
        assert_eq!(path_globs(&slash), [glob(&folder)]);
        assert!(path_globs(Path::new("/x"))[0].starts_with("//x"));
    }
}
