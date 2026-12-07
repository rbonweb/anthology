//! `anthology helper setup preview|apply`: what the setup step shows the user, and the
//! one write it makes after they agree.
//!
//! [`preview`] writes nothing. It reports what it found (key files by name, never by value), the
//! config it would save as a diff, and the statements the user must see before they agree.
//! [`apply`] writes only `config.json` (through [`config::save`]) and, when asked and the repo is
//! approved, the repo's `"helper": true` switch through a function the CLI passes in: the write
//! lives in `anthology-runtime`, which this crate cannot depend on. Neither touches the user's
//! `~/.claude/settings.json` or `~/.claude.json`.
//!
//! The key value is read only for `--check`, held in a secret that prints as `[redacted]`, and
//! never reaches any JSON, error or file made here.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;

use anthology_core::Env;
use anthology_pycompat::json::{self, DumpOpts, Map, Value};

use crate::config::{self, Connection, EngineKind, HelperConfig, QuotaBehavior, Role, RoleSpec};
use crate::failover::Failure;
use crate::http::{self, CheckResult, Endpoints};
use crate::keyfile;
use crate::pairing::Endpoint;
use crate::plugin_option;
use crate::terms;

/// The test console URL. Read only in debug builds, so a release binary never has the override.
#[cfg(debug_assertions)]
const TEST_CONSOLE: &str = "ANTHOLOGY_HELPER_TEST_CONSOLE";

/// The most bytes read from a repo's `.claude/anthology.json`: the runtime reads 64 KiB of it
/// (`project::config`), and a file that is longer does not parse there, so it does not here.
const MAX_REPO_FILE: u64 = 65536;
/// The most bytes read from the saved `config.json` for the diff.
const MAX_CONFIG_FILE: u64 = 1 << 20;
/// A diff is refused when a file, after the common start and end are cut, has more lines.
const MAX_DIFF_LINES: usize = 5000;
/// The repo file the switch lives in, relative to the repo root.
const REPO_FILE_REL: &str = ".claude/anthology.json";

/// What the user is told before they agree, word for word.
const SAYS: [&str; 9] = [
    "Files in a job's scope go to OpenCode and then to the model's provider (Anthropic for the console roles, under your own key and its terms).",
    "The helper sets no budget of its own: only the provider's limits stop a run. Spend per connection is reported from Claude Code's list-price estimate and can differ from your invoice.",
    "Keep Extra Usage off on Go.",
    "Haiku-tier work now runs on your key, not in an in-session Haiku subagent.",
    "The defaults were picked for Europe and US regions.",
    "The worker is Claude Code, so it can reach the MCP servers a job lists, and each job lists only what it needs.",
    "Anthropic does not support routing Claude Code to non-Claude models through a gateway; the go roles do that, and you decide.",
    "Once the helper is on for a repo, each session start there sends your key and one tiny test call to OpenCode to check that the default role's model can be reached on Console: one call per enabled connection until one answers, at most once every 30 minutes, with up to 4 seconds of waiting when it asks.",
    "See the disclaimer in docs/helper.md.",
];

/// The owner's four points, and the line about the user's own key.
const DISCLAIMER: &str = "You choose the providers and the models. Their pricing, limits and data terms, including whether they keep or train on what is sent, are the terms in question. Those terms are between you and the provider. Anthology's authors take no responsibility for them. The same goes for your own OpenCode key and its terms.";

/// What the user asked for. Everything is optional: an argument left out keeps the saved config's
/// value, or the shipped default when there is no config yet.
#[derive(Clone, Debug, Default)]
pub struct SetupArgs {
    /// Where the command runs: the repo the switch would go in.
    pub cwd: PathBuf,
    /// The key file's name in `~/.config/anthology-helper/`.
    pub key_file: Option<String>,
    /// The variable in that file that holds the key.
    pub key_var: Option<String>,
    /// `(provider id, label)`, typed by the user: the Console lists no connections.
    pub connections: Vec<(String, String)>,
    /// The user has Go: adds the `bulk` role when there is none.
    pub go: bool,
    /// Roles typed by the user, which replace the saved or default role.
    pub roles: Vec<(Role, Endpoint, String)>,
    pub quota: Option<QuotaBehavior>,
    /// Ask the Console once per enabled connection (`apply` asks after it has written).
    pub check: bool,
    /// Turn the helper on for the repo (apply only, and only when the repo is approved).
    pub repo_on: bool,
}

/// What the CLI knows about the repo, which this crate cannot ask: its root, whether it was
/// approved in `/anthology:setup`, and whether its `helper` switch is already on.
#[derive(Clone, Debug)]
pub struct Repo {
    pub root: PathBuf,
    pub approved: bool,
    pub helper: bool,
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

fn strings(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| text(s)).collect())
}

/// `{"ok": false, "errors": […]}`.
fn refused(errors: &[String]) -> Value {
    object(vec![
        ("ok", Value::Bool(false)),
        ("errors", strings(errors)),
    ])
}

/// The config to save, and what is wrong with it.
struct Plan {
    /// The key file and variable the config names; `None` when they could not be settled.
    key: Option<(String, String)>,
    cfg: HelperConfig,
    /// The saved file's own text, the base of the diff: re-printing the parsed config would hide
    /// a change that only touches how the file is written.
    old_text: Option<String>,
    /// The ids of the plugin option when it controls the connection list; empty otherwise.
    option_ids: Vec<String>,
    errors: Vec<String>,
}

/// The text of the saved `config.json`; `None` when there is none or it cannot be read as text
/// (`config::load` has already reported that).
fn read_config_text(env: &Env) -> Option<String> {
    let path = config::config_path(env);
    if !fs::symlink_metadata(&path).ok()?.file_type().is_file() {
        return None;
    }
    let bytes = read_prefix(&path, MAX_CONFIG_FILE).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// At most `max` bytes of a file.
fn read_prefix(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(max).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The key file and variable to use: the two arguments, else the saved config's, else the only
/// key file found.
fn settle_key(
    env: &Env,
    a: &SetupArgs,
    old: Option<&HelperConfig>,
) -> Result<(String, String), String> {
    match (&a.key_file, &a.key_var) {
        (Some(file), Some(var)) => return Ok((file.clone(), var.clone())),
        (Some(_), None) | (None, Some(_)) => {
            return Err("--key-file and --key-var go together".to_string());
        }
        (None, None) => {}
    }
    if let Some(cfg) = old {
        return Ok((cfg.key_file.clone(), cfg.key_var.clone()));
    }
    let mut found = keyfile::find_key_files(env);
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(
            "no key file found in ~/.config/anthology-helper/; create one there first".to_string(),
        ),
        _ => Err("several key files found; pass --key-file and --key-var".to_string()),
    }
}

fn plan(env: &Env, a: &SetupArgs, repo: &Repo) -> Plan {
    let mut errors = Vec::new();
    let old = match config::load(env) {
        Ok(old) => old,
        Err(e) => {
            errors.push(e);
            None
        }
    };
    let key = match settle_key(env, a, old.as_ref()) {
        Ok(key) => Some(key),
        Err(e) => {
            errors.push(e);
            None
        }
    };
    let (file, var) = key.clone().unwrap_or_default();
    // While the plugin option holds ids, it is the connection list: typed ids are refused.
    let option_ids = plugin_option::stored(env);
    if !option_ids.is_empty() && !a.connections.is_empty() {
        errors.push(format!(
            "--connection is refused: the plugin option {} controls the connection list; set the ids {}, or clear that option to type them here",
            plugin_option::OPTION_KEY,
            plugin_option::WHERE_TO_SET
        ));
    }
    // Go and no connection on a first setup: the shipped defaults are console roles, which need a
    // connection, so they are left out and the user's own `--role` values define the roles.
    let go_only = old.is_none() && a.go && a.connections.is_empty() && option_ids.is_empty();
    let mut cfg = old
        .clone()
        .unwrap_or_else(|| config::defaults(&file, &var, Vec::new(), false));
    if go_only {
        cfg.roles
            .retain(|_, spec| spec.endpoint != Endpoint::Console);
    }
    cfg.key_file = file.clone();
    cfg.key_var = var.clone();
    if option_ids.is_empty() {
        for (id, label) in &a.connections {
            match cfg.connections.iter_mut().find(|c| &c.id == id) {
                Some(c) => c.label = label.clone(),
                None => cfg.connections.push(Connection {
                    id: id.clone(),
                    label: label.clone(),
                    enabled: true,
                }),
            }
        }
    } else {
        plugin_option::apply_ids(&mut cfg, &option_ids);
    }
    if a.go && !cfg.roles.contains_key(&Role::Bulk) {
        let mut shipped = config::defaults(&file, &var, Vec::new(), true).roles;
        if let Some(spec) = shipped.remove(&Role::Bulk) {
            cfg.roles.insert(Role::Bulk, spec);
        }
    }
    for (role, endpoint, model) in &a.roles {
        cfg.roles.insert(
            *role,
            RoleSpec {
                endpoint: *endpoint,
                engine: EngineKind::ClaudeCode,
                model: model.clone(),
            },
        );
    }
    if let Some(quota) = a.quota {
        cfg.quota = quota;
    }
    if go_only && !cfg.roles.contains_key(&Role::Default) {
        errors.push(
            "a Go-only setup (--go and no --connection) needs a default role: pass --role default=go:<model>"
                .to_string(),
        );
    }
    // A key that could not be settled already has its error; its placeholder names would add
    // false ones.
    if key.is_some() {
        errors.extend(config::validate(&cfg));
        if let Err(e) = keyfile::check_key_file(env, &file, &var) {
            errors.push(format!("key file {file:?}: {e}"));
        }
    }
    // Whatever would make the switch write refuse is an error now, so the config is never saved
    // when the switch that goes with it would fail.
    if a.repo_on
        && repo.approved
        && let Err(e) = repo_file_state(&repo.root)
    {
        errors.push(e);
    }
    Plan {
        key,
        cfg,
        old_text: read_config_text(env),
        option_ids,
        errors,
    }
}

/// The key folder's mode must be 700 and the file's 600; a link or a missing file is not ok.
fn mode_is(path: &Path, want_file: bool, mode: u32) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        let kind_ok = if want_file {
            m.file_type().is_file()
        } else {
            m.file_type().is_dir()
        };
        kind_ok && m.permissions().mode() & 0o7777 == mode
    })
}

fn key_file_rows(env: &Env, found: &[(String, String)]) -> Value {
    let dir = keyfile::key_dir(env);
    let dir_ok = mode_is(&dir, false, 0o700);
    Value::Array(
        found
            .iter()
            .map(|(file, var)| {
                object(vec![
                    ("file", text(file)),
                    ("var", text(var)),
                    (
                        "mode_ok",
                        Value::Bool(mode_is(&dir.join(file), true, 0o600)),
                    ),
                    ("dir_mode_ok", Value::Bool(dir_ok)),
                ])
            })
            .collect(),
    )
}

/// The HTTPS proxy the environment names (`HTTPS_PROXY`, else `https_proxy`), if any.
fn proxy(env: &Env) -> Option<String> {
    ["HTTPS_PROXY", "https_proxy"]
        .iter()
        .filter_map(|name| env.get(name))
        .find(|v| !v.is_empty())
        .map(str::to_string)
}

pub(crate) fn endpoints(env: &Env) -> Endpoints {
    let mut ep = Endpoints {
        proxy: proxy(env),
        ..Endpoints::default()
    };
    #[cfg(debug_assertions)]
    if let Some(url) = env.get(TEST_CONSOLE) {
        ep.console = url.to_string();
    }
    ep
}

fn failure_word(f: &Failure) -> &'static str {
    match f {
        Failure::Credit => "credit",
        Failure::Auth => "auth",
        Failure::Access => "access",
        Failure::Quota { .. } => "quota",
        Failure::Down => "down",
    }
}

/// `{ok:true}`, or `{ok:false, reason, detail}`: `reason` is one bare word (`credit`, `auth`,
/// `access`, `quota` or `down` from a call, `unchecked` when no call could be made) and `detail`
/// the sentence behind it.
fn check_row(failed: Option<(&str, String)>) -> Value {
    match failed {
        None => object(vec![("ok", Value::Bool(true))]),
        Some((reason, detail)) => object(vec![
            ("ok", Value::Bool(false)),
            ("reason", text(reason)),
            ("detail", Value::Str(detail)),
        ]),
    }
}

/// One check call per enabled connection, each on its own thread (a call can take 30 seconds),
/// answered in config order; a disabled connection is `null`.
fn run_checks(env: &Env, plan: &Plan) -> Vec<Value> {
    let cfg = &plan.cfg;
    let unchecked = |why: &str| -> Vec<Value> {
        cfg.connections
            .iter()
            .map(|c| {
                if c.enabled {
                    check_row(Some(("unchecked", why.to_string())))
                } else {
                    Value::Null
                }
            })
            .collect()
    };
    let Some((file, var)) = &plan.key else {
        return unchecked("there is no key file to check with");
    };
    let key = match keyfile::read_key(env, file, var) {
        Ok(secret) => secret,
        Err(e) => return unchecked(&format!("cannot use the key file {file:?}: {e}")),
    };
    let Some(spec) = cfg
        .roles
        .get(&Role::Default)
        .filter(|s| s.endpoint == Endpoint::Console)
    else {
        return unchecked("there is no console default role to check with");
    };
    let ep = endpoints(env);
    thread::scope(|scope| {
        let calls: Vec<_> = cfg
            .connections
            .iter()
            .map(|c| {
                c.enabled
                    .then(|| scope.spawn(|| http::console_check(&ep, &key, &c.id, &spec.model)))
            })
            .collect();
        calls
            .into_iter()
            .map(|call| {
                let Some(call) = call else {
                    return Value::Null;
                };
                match call.join() {
                    Ok(CheckResult::Ok) => check_row(None),
                    Ok(CheckResult::Failed { failure, detail }) => {
                        check_row(Some((failure_word(&failure), detail)))
                    }
                    Err(_) => check_row(Some((
                        "down",
                        "the check call stopped unexpectedly".to_string(),
                    ))),
                }
            })
            .collect()
    })
}

/// The connections in config order, each with its `check` row (`null` when it has none).
fn connection_rows(cfg: &HelperConfig, checks: &[Value]) -> Value {
    Value::Array(
        cfg.connections
            .iter()
            .enumerate()
            .map(|(i, c)| {
                object(vec![
                    ("id", text(&c.id)),
                    ("label", text(&c.label)),
                    ("enabled", Value::Bool(c.enabled)),
                    ("check", checks.get(i).cloned().unwrap_or(Value::Null)),
                ])
            })
            .collect(),
    )
}

/// Where the connection ids come from: `{"kind": "plugin_option", "option": …, "ids": […]}` when
/// the plugin option controls the list, else `{"kind": "config"}` (the user types them).
fn connections_source(option_ids: &[String]) -> Value {
    if option_ids.is_empty() {
        return object(vec![("kind", text("config"))]);
    }
    object(vec![
        ("kind", text("plugin_option")),
        ("option", text(plugin_option::OPTION_KEY)),
        ("ids", strings(option_ids)),
    ])
}

fn role_rows(roles: &BTreeMap<Role, RoleSpec>) -> Value {
    Value::Array(
        roles
            .iter()
            .map(|(role, spec)| {
                object(vec![
                    ("role", text(role.name())),
                    ("endpoint", text(spec.endpoint.name())),
                    ("model", text(&spec.model)),
                    ("note", terms::note(&spec.model).map_or(Value::Null, text)),
                ])
            })
            .collect(),
    )
}

/// A unified diff of one whole file as a single hunk; `old` is `None` for a file that is new.
/// Empty when nothing changes. The lines both files start and end with are cut first, so only
/// the changed middle is compared; a middle of more than [`MAX_DIFF_LINES`] lines in either file
/// is not diffed at all.
fn unified(name: &str, old: Option<&str>, new: &str) -> String {
    let old_text = old.unwrap_or("");
    if old.is_some() && old_text == new {
        return String::new();
    }
    let a: Vec<&str> = old_text.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (mid_a, mid_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if mid_a.len() > MAX_DIFF_LINES || mid_b.len() > MAX_DIFF_LINES {
        return "file too large to diff".to_string();
    }
    // Longest common run of the middle, by table (a length is at most 5,000, so it fits `u16`).
    let mut table = vec![vec![0u16; mid_b.len() + 1]; mid_a.len() + 1];
    for i in (0..mid_a.len()).rev() {
        for j in (0..mid_b.len()).rev() {
            table[i][j] = if mid_a[i] == mid_b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut body = String::new();
    for line in &a[..head] {
        body.push_str(&format!(" {line}\n"));
    }
    let (mut i, mut j) = (0, 0);
    while i < mid_a.len() || j < mid_b.len() {
        if i < mid_a.len() && j < mid_b.len() && mid_a[i] == mid_b[j] {
            body.push_str(&format!(" {}\n", mid_a[i]));
            i += 1;
            j += 1;
        } else if j < mid_b.len() && (i == mid_a.len() || table[i][j + 1] >= table[i + 1][j]) {
            body.push_str(&format!("+{}\n", mid_b[j]));
            j += 1;
        } else {
            body.push_str(&format!("-{}\n", mid_a[i]));
            i += 1;
        }
    }
    for line in &a[a.len() - tail..] {
        body.push_str(&format!(" {line}\n"));
    }
    let from = match old {
        Some(_) => format!("a/{name}"),
        None => "/dev/null".to_string(),
    };
    let start = |n: usize| if n == 0 { 0 } else { 1 };
    format!(
        "--- {from}\n+++ b/{name}\n@@ -{},{} +{},{} @@\n{body}",
        start(a.len()),
        a.len(),
        start(b.len()),
        b.len()
    )
}

/// The repo's switch file as the runtime's `write_setting` would meet it: its raw text (`None`
/// when there is no file) and its object. The error is what `write_setting` refuses on, in its
/// words: a `.claude` folder that is a link, a file that is a link or has more than one hard
/// link, or one that is not a JSON object (the runtime reads at most 64 KiB of it).
fn repo_file_state(root: &Path) -> Result<(Option<String>, Map), String> {
    use std::os::unix::fs::MetadataExt;
    let refuse = |why: &str| Err(format!("{REPO_FILE_REL}: {why}; nothing written"));
    let is_link = |m: &fs::Metadata| m.file_type().is_symlink();
    if fs::symlink_metadata(root.join(".claude")).is_ok_and(|m| is_link(&m)) {
        return refuse("the .claude folder is a link");
    }
    let path = root.join(REPO_FILE_REL);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, Map::new())),
        Err(_) => return refuse("it cannot be read"),
        Ok(m) if is_link(&m) => return refuse("it is a link"),
        Ok(m) if m.nlink() > 1 => return refuse("it has more than one hard link"),
        Ok(m) if !m.file_type().is_file() => return refuse("it is not a JSON object"),
        Ok(_) => {}
    }
    let Ok(bytes) = read_prefix(&path, MAX_REPO_FILE) else {
        return refuse("it cannot be read");
    };
    let raw = String::from_utf8_lossy(&bytes).into_owned();
    match json::loads(&raw).ok().and_then(Value::into_object) {
        Some(map) => Ok((Some(raw), map)),
        None => refuse("it is not a JSON object"),
    }
}

/// The diff the repo switch would make, as `write_setting` would write it, against the file's
/// raw text.
fn repo_diff(root: &Path) -> Result<String, String> {
    let (old, mut map) = repo_file_state(root)?;
    map.insert("helper".to_string(), Value::Bool(true));
    let opts = DumpOpts {
        ensure_ascii: false,
        ..json::INDENT2
    };
    let new = json::dumps(&Value::Object(map), &opts) + "\n";
    Ok(unified(REPO_FILE_REL, old.as_deref(), &new))
}

/// File names in the old key folder `~/.config/anthology/` that look like key files, names only.
/// Only the names leave this function, never what is in the files.
fn stray_key_files(env: &Env) -> Vec<String> {
    let dir = anthology_core::paths::home(env)
        .join(".config")
        .join("anthology");
    let mut names: Vec<String> = keyfile::find_in(&dir).into_iter().map(|(f, _)| f).collect();
    names.dedup();
    names
}

/// What setup would do, as JSON. `repo` is what the CLI knows of the repo; `detect` reports
/// whether `opencode models` lists `opencode-go/` (the CLI runs it only when `opencode` is on
/// PATH, with a time limit). Writes nothing.
///
/// `offer` is false when there is no key file and no Go: then nothing else is computed and
/// there is nothing to say.
pub fn preview(env: &Env, a: &SetupArgs, repo: &Repo, detect: &dyn Fn() -> bool) -> Value {
    let found = keyfile::find_key_files(env);
    let go_seen = detect();
    let stray = stray_key_files(env);
    let offer = !found.is_empty() || go_seen || !stray.is_empty();
    if !offer {
        return object(vec![
            ("offer", Value::Bool(false)),
            ("key_files", Value::Array(Vec::new())),
            ("go_seen", Value::Bool(false)),
            ("says", Value::Array(Vec::new())),
        ]);
    }
    let mut plan = plan(env, a, repo);
    let checks = if a.check {
        run_checks(env, &plan)
    } else {
        Vec::new()
    };
    let connections = connection_rows(&plan.cfg, &checks);
    let config_diff = if plan.key.is_some() {
        let new = config::to_json(&plan.cfg);
        Value::Str(unified("config.json", plan.old_text.as_deref(), &new))
    } else {
        Value::Null
    };
    // The switch is shown for any approved repo, since the skill previews before it knows
    // whether the user wants it; a file `write_setting` would refuse is an error then too (with
    // `--repo-on` the plan has already reported it).
    let repo_diff = if !repo.approved {
        Value::Null
    } else {
        match repo_diff(&repo.root) {
            Ok(_) if repo.helper => Value::Str(String::new()),
            Ok(diff) => Value::Str(diff),
            Err(e) => {
                if !a.repo_on {
                    plan.errors.push(e);
                }
                Value::Null
            }
        }
    };
    object(vec![
        ("offer", Value::Bool(true)),
        ("key_files", key_file_rows(env, &found)),
        ("stray_key_files", strings(&stray)),
        ("go_seen", Value::Bool(go_seen)),
        ("connections", connections),
        ("connections_source", connections_source(&plan.option_ids)),
        ("roles", role_rows(&plan.cfg.roles)),
        ("errors", strings(&plan.errors)),
        (
            "diffs",
            object(vec![("config", config_diff), ("repo", repo_diff)]),
        ),
        (
            "repo",
            object(vec![
                ("root", Value::Str(repo.root.to_string_lossy().into_owned())),
                ("approved", Value::Bool(repo.approved)),
                ("helper", Value::Bool(repo.helper)),
            ]),
        ),
        ("says", strings(&SAYS.map(str::to_string))),
        ("disclaimer", text(DISCLAIMER)),
    ])
}

/// Saves the config, and with `repo_on` and an approved repo turns the repo switch on through
/// `write_switch` (the CLI passes `write_setting(root, "helper", true)`). Refuses, writing
/// nothing, when the plan has errors or the key file fails its checks.
pub fn apply(
    env: &Env,
    a: &SetupArgs,
    repo: &Repo,
    write_switch: &dyn Fn(&Path) -> Result<bool, String>,
) -> Value {
    apply_with(env, a, repo, write_switch, &|| {})
}

/// [`apply`], and `release` is called once everything is written, before the first check call.
/// The CLI lets go of the config lock there: a check call can take 30 seconds, and nothing the
/// lock guards is left to do.
pub fn apply_with(
    env: &Env,
    a: &SetupArgs,
    repo: &Repo,
    write_switch: &dyn Fn(&Path) -> Result<bool, String>,
    release: &dyn Fn(),
) -> Value {
    let plan = plan(env, a, repo);
    if !plan.errors.is_empty() {
        return refused(&plan.errors);
    }
    if let Err(e) = config::save(env, &plan.cfg) {
        return refused(&[e]);
    }
    // What setup saved may change the answer of the session-start check.
    crate::session_check::clear_cache(env);
    let switch = if !a.repo_on {
        "not requested"
    } else if !repo.approved {
        "repo not approved"
    } else {
        match write_switch(&repo.root) {
            Ok(true) => "written",
            Ok(false) => "unchanged",
            Err(e) => {
                let mut out = refused(&[e]);
                if let Value::Object(map) = &mut out {
                    map.insert("config_written".to_string(), Value::Bool(true));
                }
                return out;
            }
        }
    };
    let mut out = vec![
        ("ok", Value::Bool(true)),
        (
            "config",
            Value::Str(config::config_path(env).to_string_lossy().into_owned()),
        ),
        ("repo_switch", text(switch)),
    ];
    // Everything is written: a check that fails changes nothing that was saved.
    release();
    if a.check {
        let checks = run_checks(env, &plan);
        out.push(("connections", connection_rows(&plan.cfg, &checks)));
    }
    object(out)
}
