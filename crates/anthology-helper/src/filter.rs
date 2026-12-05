//! The per-job tool filter: deny first, then allow only what the job needs.
//!
//! `allowed_tools` (and the same list as `allow_rules`) names what the worker may use.
//! `disallowed_tools` names what is off whatever else says. `deny_rules` go in the run's
//! `--settings` file and hold even inside the job folder: the key folder, private folders, env
//! files and the commands that reach the network or git.

use std::path::{Path, PathBuf};

use crate::config::Mode;
use crate::mcp::McpTool;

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

/// What the filter is built from. Every folder is an absolute path.
#[derive(Clone, Copy, Debug)]
pub struct FilterInput<'a> {
    pub mode: Mode,
    /// The job folder: where the worker works.
    pub folder: &'a Path,
    /// Extra files the job may read but never change.
    pub inputs_dir: Option<&'a Path>,
    /// The test wrapper a write job may run.
    pub wrapper: Option<&'a Path>,
    /// The MCP tools the brief names; none means every MCP tool is off.
    pub mcp_tools: &'a [McpTool],
    /// The skills the brief names; none means the Skill tool is off.
    pub skills: &'a [String],
    /// Folders the worker may never read.
    pub private_dirs: &'a [PathBuf],
    /// The helper's key folder.
    pub key_dir: &'a Path,
}

/// Tools that are off in every job.
const ALWAYS_OFF: [&str; 6] = [
    "WebFetch",
    "WebSearch",
    "Agent",
    "Task",
    "NotebookEdit",
    "SlashCommand",
];

/// Tools a read job loses on top of those.
const READ_OFF: [&str; 3] = ["Bash", "Edit", "Write"];

/// Deny rules that hold for every job, inside its folder or not. The key and private folders
/// are added in `build`.
const DENIED: [&str; 7] = [
    "Read(**/.env)",
    "Read(**/.env.*)",
    "Edit(**/.env)",
    "Edit(**/.env.*)",
    "Bash(git:*)",
    "Bash(curl:*)",
    "Bash(wget:*)",
];

/// The path rules for `p`: `//<given>/**`, and `//<canonical>/**` when the folder is reached
/// through a link and the two differ. The double slash makes the rule absolute.
pub fn path_globs(p: &Path) -> Vec<String> {
    let glob = |p: &Path| {
        let s = p.to_string_lossy();
        format!("/{}/**", s.trim_end_matches('/'))
    };
    let mut out = vec![glob(p)];
    if let Ok(real) = p.canonicalize() {
        let g = glob(&real);
        if !out.contains(&g) {
            out.push(g);
        }
    }
    out
}

fn push_unique(list: &mut Vec<String>, rule: String) {
    if !list.contains(&rule) {
        list.push(rule);
    }
}

/// Builds the rules for one job.
pub fn build(input: &FilterInput) -> Filter {
    let mut allowed = Vec::new();
    let folder_tools: &[&str] = match input.mode {
        Mode::Write => &["Read", "Edit", "Write", "Glob", "Grep"],
        Mode::Read => &["Read", "Glob", "Grep"],
    };
    for glob in path_globs(input.folder) {
        for tool in folder_tools {
            push_unique(&mut allowed, format!("{tool}({glob})"));
        }
    }
    if let Some(inputs) = input.inputs_dir {
        for glob in path_globs(inputs) {
            for tool in ["Read", "Glob", "Grep"] {
                push_unique(&mut allowed, format!("{tool}({glob})"));
            }
        }
    }
    if let (Mode::Write, Some(wrapper)) = (input.mode, input.wrapper) {
        let w = wrapper.to_string_lossy();
        push_unique(&mut allowed, format!("Bash({w})"));
        push_unique(&mut allowed, format!("Bash({w}:*)"));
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

    let mut deny = Vec::new();
    for dir in std::iter::once(input.key_dir).chain(input.private_dirs.iter().map(PathBuf::as_path))
    {
        for glob in path_globs(dir) {
            push_unique(&mut deny, format!("Read({glob})"));
        }
    }
    for rule in DENIED {
        push_unique(&mut deny, rule.to_string());
    }

    Filter {
        allow_rules: allowed.clone(),
        allowed_tools: allowed,
        disallowed_tools: disallowed,
        deny_rules: deny,
    }
}
