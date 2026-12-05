//! The per-run Claude Code settings file: everything OpenCode needs goes here and nowhere else.
//!
//! The add-on rule: the helper never writes the user's or the project's Claude Code settings, the
//! login in `~/.claude.json`, the keychain or the provider choice. One `--settings` file per run
//! carries the endpoint, the model ids, the empty overrides and the tool rules, and it is deleted
//! when the run ends. The key is never in it: `apiKeyHelper` names a script that prints it.

use std::io;
use std::path::{Path, PathBuf};

use anthology_core::fsx;
use anthology_pycompat::json::{self, Map, Value};

use crate::engine::EngineJob;
use crate::filter::Filter;

/// Variables the run settings set to `""`, so that nothing from the user's own settings or login
/// (a gateway token, a cloud provider switch, a saved OAuth token) decides which service the run
/// talks to or bills. Measured on Claude Code 2.1.332: the run settings `env` wins over the
/// user's `settings.json` and over the parent environment. The first eight were each shown to be
/// needed; the rest close the other routes to a credential or a different service.
pub const EMPTIED_VARS: &[&str] = &[
    "ANTHROPIC_AUTH_TOKEN",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
    "CLAUDE_CODE_USE_GATEWAY",
    "ANTHROPIC_BEDROCK_BASE_URL",
    "ANTHROPIC_BEDROCK_MANTLE_BASE_URL",
    "ANTHROPIC_VERTEX_BASE_URL",
    "ANTHROPIC_FOUNDRY_BASE_URL",
    "ANTHROPIC_AWS_BASE_URL",
    "ANTHROPIC_GOOGLE_CLOUD_BASE_URL",
    "ANTHROPIC_FOUNDRY_API_KEY",
    "ANTHROPIC_FOUNDRY_AUTH_TOKEN",
    "ANTHROPIC_AWS_API_KEY",
    "AWS_BEARER_TOKEN_BEDROCK",
    "ANTHROPIC_IDENTITY_TOKEN",
    "ANTHROPIC_IDENTITY_TOKEN_FILE",
    "ANTHROPIC_CUSTOM_HEADERS",
    // Not credentials: the ways a user's own settings could route or inspect the run's traffic
    // (a proxy, an extra certificate authority, options for the Node runtime).
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
    "SSL_CERT_FILE",
    "NODE_OPTIONS",
];

/// Tools that are always off, whatever the filter says (ruling R4): the two names under which a
/// sub-agent starts (the init event says `Task`, the API says `Agent`), and the twelve tools that
/// are on by default and let a worker schedule, message, spawn or leave its folder.
///
/// Task 13's `filter.rs` may list some of these too; the union is what a run gets.
pub const ALWAYS_DISALLOWED: &[&str] = &[
    "Task",
    "Agent",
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

/// The places where Claude Code keeps its own configuration, below a `.claude` folder: a worker
/// that could change them would widen the permissions of the next run, or run code in a hook.
/// Not the whole `.claude` folder: write jobs work in `<repo>/.claude/worktrees/helper-*`, and a
/// rule on `**/.claude/**` would deny the job folder itself (measured).
const CLAUDE_CONFIG_PATHS: [&str; 7] = [
    "settings.json",
    "settings.local.json",
    "hooks/**",
    "commands/**",
    "agents/**",
    "skills/**",
    "plugins/**",
];

/// Deny rules that keep a worker out of Claude Code's own configuration (see
/// `CLAUDE_CONFIG_PATHS`), as a relative and as an absolute pattern, for reading and for editing,
/// and out of the `.claude.json` login file.
fn claude_config_deny() -> Vec<String> {
    let mut rules = Vec::new();
    for tool in ["Read", "Edit"] {
        for prefix in ["**/.claude", "//**/.claude"] {
            for path in CLAUDE_CONFIG_PATHS {
                rules.push(format!("{tool}({prefix}/{path})"));
            }
        }
        rules.push(format!("{tool}(**/.claude.json)"));
        rules.push(format!("{tool}(//**/.claude.json)"));
    }
    rules
}

/// The model variables, all set to the run's model id.
const MODEL_VARS: [&str; 5] = [
    "ANTHROPIC_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
];

/// `items`, then `more`, each name once and in order.
fn union(items: &[String], more: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items.iter().map(String::as_str).chain(more.iter().copied()) {
        if !out.iter().any(|o| o == item) {
            out.push(item.to_string());
        }
    }
    out
}

/// Whether the filter allows a skill by name (`Skill(<name>)`, or `Skill`). One answer for the two
/// places that depend on it: the bare `Skill` deny rule and `--disable-slash-commands`.
pub fn skills_named(filter: &Filter) -> bool {
    filter
        .allow_rules
        .iter()
        .any(|r| r == "Skill" || r.starts_with("Skill("))
}

/// Whether the filter allows any shell command (the test wrapper, as `Bash(<path>)`).
fn shell_allowed(filter: &Filter) -> bool {
    filter
        .allow_rules
        .iter()
        .any(|r| r == "Bash" || r.starts_with("Bash("))
}

/// The tools the run must not have: the filter's own list, the always-disallowed tools, `Skill`
/// unless a skill is named, and `Bash` when the filter allows no command.
///
/// With no skill named, `--disable-slash-commands` is the second lock, as measured: a brief that
/// starts with `/skill-name` expands one without the flag. The `Bash` rule matters because rules
/// from the user's own settings merge with ours: a user who allows `Bash` there (measured) would
/// otherwise hand a job without tests a shell. A deny rule wins over every allow rule.
pub fn disallowed_tools(filter: &Filter) -> Vec<String> {
    let mut extra: Vec<&str> = ALWAYS_DISALLOWED.to_vec();
    if !skills_named(filter) {
        extra.push("Skill");
    }
    if !shell_allowed(filter) {
        extra.push("Bash");
    }
    union(&filter.disallowed_tools, &extra)
}

/// `path` as one word of the shell command that runs it: as is when it needs no quoting, else in
/// single quotes (`'` written `'\''`). Claude Code runs `apiKeyHelper` through a shell.
fn shell_word(path: &Path) -> String {
    let s = path.to_string_lossy();
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+=:@%,".contains(c));
    if plain {
        s.into_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn list(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| text(s)).collect())
}

/// The run settings: `{"apiKeyHelper", "env", "permissions": {"allow", "deny"}}`.
pub fn run_settings(job: &EngineJob) -> Value {
    let mut env = Map::new();
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        text(job.endpoint.base_url()),
    );
    for var in MODEL_VARS {
        env.insert(var.to_string(), text(&job.model_id));
    }
    for var in EMPTIED_VARS {
        env.insert((*var).to_string(), text(""));
    }
    for (var, value) in [
        ("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
        ("ENABLE_TOOL_SEARCH", "true"),
        ("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1"),
    ] {
        env.insert(var.to_string(), text(value));
    }

    let config_rules = claude_config_deny();
    let mut deny_more: Vec<&str> = config_rules.iter().map(String::as_str).collect();
    let tools = disallowed_tools(&job.filter);
    deny_more.extend(tools.iter().map(String::as_str));
    let deny = union(&job.filter.deny_rules, &deny_more);
    let mut permissions = Map::new();
    permissions.insert("allow".to_string(), list(&job.filter.allow_rules));
    permissions.insert("deny".to_string(), list(&deny));
    permissions.insert("defaultMode".to_string(), text("default"));
    permissions.insert("disableBypassPermissionsMode".to_string(), text("disable"));

    let mut root = Map::new();
    root.insert(
        "apiKeyHelper".to_string(),
        text(&shell_word(&job.key_helper)),
    );
    root.insert("env".to_string(), Value::Object(env));
    root.insert("permissions".to_string(), Value::Object(permissions));
    Value::Object(root)
}

/// Writes `v` to `<run_dir>/settings.json`, mode 0600. An old file there is removed first (a link
/// is removed, never followed), and the new file is created exclusively and without following a
/// link, with its mode set at creation: it never holds the text with a wider mode.
pub fn write_settings(run_dir: &Path, v: &Value) -> io::Result<PathBuf> {
    let path = run_dir.join("settings.json");
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut body = json::dumps(v, &json::INDENT2);
    body.push('\n');
    fsx::create_excl(&path, body.as_bytes(), 0o600, true)
        .map_err(|e| io::Error::other(e.py_str()))?;
    Ok(path)
}
