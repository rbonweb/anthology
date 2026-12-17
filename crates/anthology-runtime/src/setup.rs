//! `anthology setup preview|apply|remove` (RT4; port of
//! `plugins/anthology/scripts/anthology_setup.py`, GC-10).
//!
//! `preview` writes nothing: the environment checks, duplicate plugins, the atl step, the
//! settings.json diff (with the sha256 of the text it came from), the memory steps and, new
//! (F-15), the located guardrails folder whose binary apply ensures. `apply` checks
//! `--expect-sha256` three times (before anything, after the downloads, right before the
//! write), records the ops in state.json before writing settings.json, ensures the
//! guardrails-pinned binary (`bootstrap.sh session --plugin guardrails --quiet --budget 60`,
//! D§8.8) and reports `guard_binary: {status}`. The preview's `subagent_model` says where
//! `CLAUDE_CODE_SUBAGENT_MODEL` is set; when that is the user settings.json it shows the
//! separate, opt-in removal, which `apply --remove-subagent-model` makes (recorded, so `remove`
//! puts the old value back). The preview's `legacy_rtk` shows what a pre-rename install left (the
//! legacy `rtk_path` key, the legacy `<data>/rtk` folder and the old history folder); once
//! settings.json is written, apply deletes it, in that order, with the same guards as `remove`
//! (a failed write deletes nothing).
//! `remove` undoes the settings edits, deletes
//! state.json, the downloaded atl, atl's history folder (`state::atl_data_dir`), the same two for
//! the legacy install, `<ah>/bin`
//! (only when `installed_plugins.json` has no `anthology-guardrails@*` entry, D§8.8), and
//! optionally drops approvals.
//!
//! Every result is a JSON object; [`main`] prints it with `indent=2` and exits 0, 1 (`ok` is
//! false) or 2 (unsupported platform). An exception Python would let reach `main` is the
//! result `{"ok": false, "error": "<Class>: <msg>"}` (GC-5).
//!
//! Seams (GC-19): [`SetupDeps`]. The memory functions are `anthology_memory`'s; the three
//! Python's tests patch (`repo_root`, `repo_key`, `approve`) and the host name are in
//! [`MemoryDeps`].
#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anthology_core::git::RealGit;
use anthology_core::repos::{REPO_SCAN_CAP, repos_below};
use anthology_core::{Env, clock, fsx, paths, platform, state};
use anthology_memory::sync::{self, Placement, SyncDeps};
use anthology_memory::{approve as memory_approve, notes, privacy, render, repo as memory_repo};
use anthology_pycompat::argparse::{self, Arg, Spec, Subcommands};
use anthology_pycompat::difflib;
use anthology_pycompat::json::{self, Map, Value};
use anthology_pycompat::path as pypath;
use anthology_pycompat::pyerr::PyExc;
use anthology_pycompat::str as pystr;
use anthology_settings::{self as settings, SettingsLimits};
use sha2::{Digest, Sha256};

use crate::atl_install;
use crate::bootstrap::{self, GuardBinaryStatus};
use crate::compat;
use crate::doctor;
use crate::guardrails_loc::{self, GUARDRAILS_PREFIX};
use crate::project::{self, AgentChoice};
use crate::project_rules;
use crate::session_start::{AtlWiring, RealAtl, StateWrite};

/// Windows (setup refuses everything there).
pub const REFUSAL: &str = "Anthology supports macOS and Linux only; it is inactive on Windows.";
/// Seconds per read for the atl download (overall about 4×): setup is where the first download
/// happens (GC-9: T = 60).
pub const ATL_TIMEOUT: f64 = 60.0;
/// Seconds the guardrails-pinned binary may take to install (D§8.8).
pub const GUARD_BUDGET: u64 = 60;
/// `_settings_error(FileNotFoundError)` (F-6: `hooks/guard.sh`).
pub const GUARD_NOT_FOUND: &str = "the anthology-guardrails guard (hooks/guard.sh) was not found \
                                   where Claude Code runs it; reinstall or repair the \
                                   anthology-guardrails plugin";
/// The first `--expect-sha256` check failed.
pub const CHANGED_SINCE_PREVIEW: &str =
    "settings.json changed since the preview; run the preview again";
/// The second or third check failed.
pub const CHANGED_DURING_SETUP: &str =
    "settings.json changed during setup; it was left untouched. Run the preview again.";
/// remove never deletes notes.
pub const NOTES_KEPT: &str = "kept (memory notes are never deleted)";
/// remove keeps `<ah>/bin` while the guardrails plugin is installed (GC-14).
pub const BIN_KEPT: &str = "kept (anthology-guardrails still uses it)";
/// The folder name under the plugin data folder, and the state.json key, that releases before
/// the rename to ATL used. Setup deletes what is left of them.
const LEGACY_RTK_DIR: &str = "rtk"; // legacy
const LEGACY_RTK_STATE_KEY: &str = "rtk_path"; // legacy

/// The memory functions Python's tests patch (`memory_sync.repo_root`, `repo_key`, `approve`,
/// and the privacy scan's `socket.gethostname`). `Default` is production.
pub struct MemoryDeps<'a> {
    /// `memory_sync.repo_root(cwd, env)`: the repo's top folder, or `None` outside a repo.
    pub repo_root: &'a dyn Fn(&Path, &Env) -> Option<PathBuf>,
    /// `memory_sync.repo_key(root, env)`.
    pub repo_key: &'a dyn Fn(&Path, &Env) -> String,
    /// `memory_sync.approve(root, env)`: the key. `PyExc::Other("UnsafeTarget", _)` is
    /// Python's `UnsafeTarget`, raised after the approval is recorded.
    pub approve: &'a dyn Fn(&Path, &Env) -> Result<String, PyExc>,
    /// `socket.gethostname()` for the privacy scan; `None` is the machine's host name.
    pub hostname: Option<fn() -> Option<String>>,
}

/// doctor's functions setup reports (RT1b). Values are the JSON setup prints.
pub struct SetupDoctor<'a> {
    /// `doctor.check_env(env, lock=<plugin root>/atl.lock, plugin_root, cwd)`, as the JSON list
    /// of `{"name", "ok", "detail"}` (args: env, plugin root, cwd).
    pub checks: &'a dyn Fn(&Env, &Path, &Path) -> Value,
    /// `doctor.installed_plugins_state(env)`: the parsed `installed_plugins.json` and `"ok"`,
    /// `"missing"` or `"unreadable"`.
    pub installed_plugins_state: &'a dyn Fn(&Env) -> (Option<Value>, &'static str),
    /// `doctor.find_duplicates(installed)`, as the JSON list of `{"plugin", "scope", "command"}`.
    pub find_duplicates: &'a dyn Fn(Option<&Value>) -> Value,
}

/// The seams of setup (GC-19). `SetupDeps::default()` is production.
pub struct SetupDeps<'a> {
    /// `(platform.system(), platform.machine())`.
    pub uname: fn() -> (String, String),
    /// `state.write(**kv)`.
    pub state_write: StateWrite<'a>,
    /// `settings_patch.write_text(path, text)`.
    pub settings_write: &'a dyn Fn(&Path, &str) -> Result<(), PyExc>,
    pub memory: MemoryDeps<'a>,
    pub doctor: SetupDoctor<'a>,
    /// `atl_install`; `None` is a missing module (`atl wiring not present`).
    pub atl: Option<&'a dyn AtlWiring>,
    /// `ensure_live_guard_binary(guard_root, budget, env)` (RT2, D§8.8).
    pub ensure_guard_binary: &'a dyn Fn(&Path, u64, &Env) -> GuardBinaryStatus,
}

fn repo_root_default(cwd: &Path, env: &Env) -> Option<PathBuf> {
    memory_repo::repo_root(cwd, env, &RealGit)
}

fn repo_key_default(root: &Path, env: &Env) -> String {
    memory_repo::repo_key(root, env, &RealGit)
}

fn approve_default(root: &Path, env: &Env) -> Result<String, PyExc> {
    memory_approve::approve(root, env, &RealGit)
}

/// `doctor.check_env(env, lock=_lock_path(root), plugin_root=root, cwd=cwd)`.
fn checks_default(env: &Env, root: &Path, cwd: &Path) -> Value {
    let deps = doctor::DoctorDeps {
        atl_lock: Some(root.join("atl.lock")),
        ..Default::default()
    };
    Value::Array(
        doctor::check_env(env, root, cwd, &deps)
            .iter()
            .map(doctor::check_value)
            .collect(),
    )
}

fn installed_plugins_state_default(env: &Env) -> (Option<Value>, &'static str) {
    doctor::installed_plugins_state(env)
}

fn find_duplicates_default(installed: Option<&Value>) -> Value {
    Value::Array(
        doctor::find_duplicates_in(installed)
            .iter()
            .map(doctor::duplicate_value)
            .collect(),
    )
}

fn settings_write_default(path: &Path, text: &str) -> Result<(), PyExc> {
    settings::write_text(path, text)
}

impl Default for MemoryDeps<'static> {
    fn default() -> MemoryDeps<'static> {
        MemoryDeps {
            repo_root: &repo_root_default,
            repo_key: &repo_key_default,
            approve: &approve_default,
            hostname: None,
        }
    }
}

impl Default for SetupDoctor<'static> {
    fn default() -> SetupDoctor<'static> {
        SetupDoctor {
            checks: &checks_default,
            installed_plugins_state: &installed_plugins_state_default,
            find_duplicates: &find_duplicates_default,
        }
    }
}

impl Default for SetupDeps<'static> {
    fn default() -> SetupDeps<'static> {
        SetupDeps {
            uname: platform::uname,
            state_write: &state::write,
            settings_write: &settings_write_default,
            memory: MemoryDeps::default(),
            doctor: SetupDoctor::default(),
            atl: Some(&RealAtl),
            ensure_guard_binary: &bootstrap::ensure_live_guard_binary,
        }
    }
}

// --- small Python semantics -----------------------------------------------------------------

/// Python truthiness of a JSON value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(json::Int::Small(n)) => *n != 0,
        Value::Int(json::Int::Big(_)) => true,
        Value::Float(f) => *f != 0.0,
        Value::Str(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `str(v)` of a JSON value: a str as is, `True`/`False`/`None`, numbers as JSON prints them
/// (Python's repr); containers as JSON (Python's repr quotes differ; only a hand-made file
/// holds one there).
fn py_str(v: &Value) -> String {
    match v {
        Value::Str(s) => s.clone(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Null => "None".into(),
        other => json::dumps(other, &json::PY_DEFAULT),
    }
}

/// `str(path)` as pathlib prints it.
fn pstr(p: &Path) -> String {
    String::from_utf8_lossy(&compat::pathlib_str(p.as_os_str().as_bytes())).into_owned()
}

fn s(v: &str) -> Value {
    Value::Str(v.into())
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.into(), v);
    }
    Value::Object(m)
}

fn strs(items: &[String]) -> Value {
    Value::Array(items.iter().map(|i| s(i)).collect())
}

fn opt_str(v: Option<String>) -> Value {
    v.map_or(Value::Null, Value::Str)
}

fn refused(error: &str) -> Value {
    obj(vec![("ok", Value::Bool(false)), ("error", s(error))])
}

/// `hashlib.sha256(text.encode("utf-8")).hexdigest()`.
fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// An exception that reaches `main`: `"<Class>: <str(exc)>"` (GC-5).
fn raised(e: PyExc) -> String {
    format!("{}: {}", e.type_name(), e.py_str())
}

/// An `OSError` for `path` from an `io::Error`.
fn os_err(e: io::Error, path: &Path) -> String {
    let mut exc = PyExc::from(e);
    if let PyExc::OSError { filename, .. } = &mut exc {
        *filename = Some(pstr(path));
    }
    raised(exc)
}

/// `(str(exc) or type(exc).__name__)`.
fn exc_text(e: &PyExc) -> String {
    let t = e.py_str();
    if t.is_empty() {
        e.type_name().to_string()
    } else {
        t
    }
}

/// `os.path.lexists`.
fn lexists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn is_symlink(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// The classes anthology-settings reports as `"<Class>: …"` that setup does not catch (it
/// catches ValueError and FileNotFoundError), so they reach `main`.
const RAISED_CLASSES: [&str; 4] = [
    "TypeError: ",
    "KeyError: ",
    "AttributeError: ",
    "RecursionError: ",
];

/// What setup's `except (ValueError, FileNotFoundError)` makes of an error.
enum Refusal {
    /// Caught: the message setup shows.
    Caught(String),
    /// Not caught: `main`'s `"<Class>: <msg>"`.
    Raised(String),
}

/// Sorts an anthology-settings error (its convention: a ValueError is `str(exc)`, any other
/// class starts with the class name). A `JSONDecodeError`, a ValueError subclass, is shown
/// without the class prefix the scanner gives it, and so is a `UnicodeDecodeError` (also one).
fn classify(msg: String) -> Refusal {
    if RAISED_CLASSES.iter().any(|c| msg.starts_with(c)) {
        return Refusal::Raised(msg);
    }
    match msg
        .strip_prefix("JSONDecodeError: ")
        .or_else(|| msg.strip_prefix("UnicodeDecodeError: "))
    {
        Some(rest) => Refusal::Caught(rest.to_string()),
        None => Refusal::Caught(msg),
    }
}

/// An anthology-settings error outside setup's `except`: `main`'s `"<Class>: <msg>"`.
fn raise_text(msg: String) -> String {
    match classify(msg) {
        Refusal::Raised(m) => m,
        Refusal::Caught(m) => format!("ValueError: {m}"),
    }
}

// --- plugin, data folder, atl ---------------------------------------------------------------

fn unsupported(deps: &SetupDeps<'_>) -> bool {
    (deps.uname)().0 == "Windows"
}

/// `cwd or os.getcwd()`.
fn effective_cwd(cwd: Option<&Path>) -> Result<PathBuf, String> {
    match cwd {
        Some(c) if !c.as_os_str().is_empty() => Ok(c.to_path_buf()),
        _ => std::env::current_dir().map_err(|e| raised(PyExc::from(e))),
    }
}

/// `_plugin_version(root)`: `str(plugin.json["version"])`, or `unknown`.
fn plugin_version(root: &Path) -> String {
    let read = || -> Option<String> {
        let raw = fs::read(root.join(".claude-plugin").join("plugin.json")).ok()?;
        let text = String::from_utf8(raw).ok()?;
        let data = json::loads(&text).ok()?;
        data.as_object()?.get("version").map(py_str)
    };
    read().unwrap_or_else(|| "unknown".into())
}

/// `_data_dir(env)`: `CLAUDE_PLUGIN_DATA`, else what session start recorded.
fn data_dir(env: &Env) -> Option<String> {
    if let Some(v) = env.get_os("CLAUDE_PLUGIN_DATA").filter(|v| !v.is_empty()) {
        return Some(v.to_string_lossy().into_owned());
    }
    state::read(env)
        .get("data_dir")
        .filter(|v| truthy(v))
        .map(py_str)
}

/// The located guardrails folder. Python's `setup_ops` asked `guardrails_loc` without a cwd
/// (the process's working folder), so this does too.
fn guardrails_root(root: &Path, env: &Env) -> Option<PathBuf> {
    guardrails_loc::inspect(root, env, Path::new("")).root
}

/// `_atl_preview(root, data_dir)`: the atl step setup would take. The target is
/// `atl_install.target` for `deps.uname`.
pub fn atl_preview(root: &Path, data_dir: Option<&str>, deps: &SetupDeps<'_>) -> Value {
    let Some(atl) = deps.atl else {
        return obj(vec![("skipped", s("atl wiring not present"))]);
    };
    let Ok(lock) = atl.load_lock(&root.join("atl.lock")) else {
        return obj(vec![("skipped", s("atl wiring not present (no atl.lock)"))]);
    };
    let (system, machine) = (deps.uname)();
    let target = match atl_install::target(&system, &machine) {
        Ok(t) => t,
        Err(e) => return obj(vec![("error", s(&exc_text(&e)))]),
    };
    let dest = data_dir
        .filter(|d| !d.is_empty())
        .map(|d| pstr(&Path::new(d).join("atl").join(&lock.version).join("atl")));
    obj(vec![
        ("version", s(&lock.version)),
        ("target", s(target.triple())),
        ("dest", opt_str(dest)),
    ])
}

/// `_atl_apply(root, data_dir)`: `(status, warning)` after the reconcile (download and verify
/// when missing or stale).
pub fn atl_apply(
    root: &Path,
    data_dir: Option<&str>,
    env: &Env,
    deps: &SetupDeps<'_>,
) -> (String, Option<String>) {
    let Some(atl) = deps.atl else {
        return ("skipped: atl wiring not present".into(), None);
    };
    let Some(dir) = data_dir.filter(|d| !d.is_empty()) else {
        return (
            "skipped: plugin data folder unknown".into(),
            Some(
                "atl was not installed: the plugin data folder is not known yet; it is installed \
                 at the next session start"
                    .into(),
            ),
        );
    };
    let failed = |e: &PyExc| {
        (
            "failed".to_string(),
            Some(format!(
                "atl install failed: {}",
                pystr::char_slice(&exc_text(e), 0, 200)
            )),
        )
    };
    let lock = match atl.load_lock(&root.join("atl.lock")) {
        Ok(l) => l,
        Err(e) => return failed(&e),
    };
    match atl.reconcile(env, Path::new(dir), &lock, ATL_TIMEOUT) {
        Err(e) => failed(&e),
        Ok(r) => match r.warning.filter(|w| !w.is_empty()) {
            Some(w) => ("warning".into(), Some(w)),
            None if r.installed => ("installed".into(), None),
            None => ("up to date".into(), None),
        },
    }
}

// --- settings -------------------------------------------------------------------------------

struct Plan {
    path: PathBuf,
    text: String,
    new_text: String,
    diff: String,
    stored: Vec<Value>,
    ops_version: String,
}

/// `read_text(path)`: `""` when it does not exist; any other error reaches `main`.
fn read_settings(path: &Path) -> Result<String, String> {
    settings::read_text(path)
        .map(Option::unwrap_or_default)
        .map_err(raised)
}

/// `_settings_plan(root, env, remove_model)`. `remove_model` adds the opt-in removal of
/// `env.CLAUDE_CODE_SUBAGENT_MODEL`, which stays out of the op version. Python's `setup_ops` raised FileNotFoundError when no
/// guardrails folder was located (it loaded the profile roots from it); the roots are compiled
/// in now (F-7), so the located folder is checked here, after the plugin-root validation, as
/// before (session start skips its ops note in that case too).
///
/// The `crossSessionInbound: accept` op (`settings::cross_session_op`) is added only while the
/// user's settings.json has no such key. Like the subagent-model removal, it is kept out of the
/// op version. The same holds for `model: sonnet` (`settings::model_op`) and `advisorModel: opus`
/// (`settings::advisor_model_op`), each added only while its own key is absent.
fn settings_plan(root: &Path, env: &Env, remove_model: bool) -> Result<Plan, Refusal> {
    let path = settings::settings_path(env);
    let text = read_settings(&path).map_err(Refusal::Raised)?;
    let ops = settings::setup_ops(root, env).map_err(classify)?;
    if guardrails_root(root, env).is_none() {
        return Err(Refusal::Caught(GUARD_NOT_FOUND.into()));
    }
    let previous = settings::stored_ops(state::read(env).get("settings_ops")).map_err(classify)?;
    let mut desired = ops.clone();
    if let Some(op) = settings::cross_session_op(&text).map_err(classify)? {
        desired.push(op);
    }
    if let Some(op) = settings::model_op(&text).map_err(classify)? {
        desired.push(op);
    }
    if let Some(op) = settings::advisor_model_op(&text).map_err(classify)? {
        desired.push(op);
    }
    if remove_model {
        desired.push(settings::subagent_model_op());
    }
    let (new_text, diff, stored) =
        settings::reconcile(&text, &desired, &previous).map_err(classify)?;
    Ok(Plan {
        path,
        text,
        new_text,
        diff,
        stored,
        ops_version: settings::ops_version(&ops, &SettingsLimits::default()),
    })
}

/// `_subagent_model(env, cwd, new_text)`: where `CLAUDE_CODE_SUBAGENT_MODEL` is set (never its
/// value). `removable` when setup can drop it from the user settings.json it edits (`new_text`
/// is that file after setup's other changes, or `None` when it cannot be edited); `diff` shows
/// that removal, redacted; `elsewhere` gives one line on removing it by hand for every other
/// place.
fn subagent_model(env: &Env, cwd: &Path, new_text: Option<&str>) -> Result<Value, String> {
    let found = compat::subagent_model_sources(env, cwd);
    let (mut removable, mut diff, mut elsewhere) = (false, String::new(), Vec::new());
    for label in &found {
        if *label == compat::USER_SETTINGS
            && let Some(text) = new_text
        {
            let (removed, d) =
                settings::apply(text, &[settings::subagent_model_op()]).map_err(raise_text)?;
            if removed != text {
                (removable, diff) = (true, d);
                continue;
            }
        }
        elsewhere.push(obj(vec![
            ("where", s(label)),
            ("how", s(compat::subagent_model_hint(label))),
        ]));
    }
    Ok(obj(vec![
        ("set_in", Value::Array(found.iter().map(|l| s(l)).collect())),
        ("removable", Value::Bool(removable)),
        ("diff", Value::Str(diff)),
        ("elsewhere", Value::Array(elsewhere)),
    ]))
}

// --- memory ---------------------------------------------------------------------------------

/// Production sync deps: privacy falls back to the hook's `HOME`, and the host name is the
/// patched one when a test gave it (`socket.gethostname`).
fn sync_deps(env: &Env, deps: &SetupDeps<'_>) -> SyncDeps<'static> {
    let mut sd = SyncDeps::from_env(env);
    if let Some(hostname) = deps.memory.hostname {
        sd.privacy.hostname = hostname;
    }
    sd
}

/// `_unsafe_dir(path)`: a symlink or not a folder (an absent path is fine).
fn unsafe_dir(path: &Path) -> bool {
    memory_repo::unsafe_dir(path).is_some()
}

/// `_personal_dir(env)`.
fn personal_dir(env: &Env) -> PathBuf {
    memory_repo::anthology_home(env).join("personal-memory")
}

/// `_repo_info(cwd, env)`: the repo's root and key.
fn repo_info(cwd: &Path, env: &Env, deps: &SetupDeps<'_>) -> Option<(PathBuf, String)> {
    let root = (deps.memory.repo_root)(cwd, env)?;
    let key = (deps.memory.repo_key)(&root, env);
    Some((root, key))
}

/// The most repos the preview lists when the folder it runs in holds repos but is not one.
const REPOS_BELOW_SHOWN: usize = 10;

/// The preview's extra `memory.repo` fields for a folder that is not a repo: `repos_below`
/// (absolute paths of the repos one level down, sorted, at most [`REPOS_BELOW_SHOWN`]) and
/// `repos_below_more` (how many were left out). Neither is set when there are no repos below.
/// A name that is not UTF-8 is never listed (a lossy path would not name the real folder), but
/// it counts in `repos_below_more`.
fn repos_below_fields(cwd: &Path) -> Vec<(&'static str, Value)> {
    let found = repos_below(cwd, REPO_SCAN_CAP);
    let repos: Vec<String> = found
        .iter()
        .filter_map(|name| name.to_str())
        .map(|name| pstr(&cwd.join(name)))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let shown = repos.len().min(REPOS_BELOW_SHOWN);
    let mut fields = vec![("repos_below", strs(&repos[..shown]))];
    if found.len() > shown {
        let more = i64::try_from(found.len() - shown).unwrap_or(i64::MAX);
        fields.push(("repos_below_more", Value::Int(json::Int::Small(more))));
    }
    fields
}

/// `_repo_mem(root)`: `<root>/.claude/memory`, or `None` if it or `.claude` is a symlink or
/// not a folder.
fn repo_mem(root: &Path) -> Option<PathBuf> {
    let claude = root.join(".claude");
    let m = claude.join("memory");
    (!unsafe_dir(&claude) && !unsafe_dir(&m)).then_some(m)
}

/// `str.splitlines(True)`.
fn splitlines_keep(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = t.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        ) {
            let mut end = i + c.len_utf8();
            if c == '\r' && matches!(it.peek(), Some((_, '\n'))) {
                it.next();
                end += 1;
            }
            out.push(&t[start..end]);
            start = end;
        }
    }
    if start < t.len() {
        out.push(&t[start..]);
    }
    out
}

/// `_diff_lines(data)`: lossy UTF-8 lines, each ending in `\n`.
fn diff_lines(data: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(data);
    splitlines_keep(&text)
        .into_iter()
        .map(|l| {
            if l.ends_with('\n') {
                l.to_string()
            } else {
                format!("{l}\n")
            }
        })
        .collect()
}

/// `"".join(difflib.unified_diff(a, b, fromfile, tofile))`.
fn note_diff(a: &[String], b: &[String], from: &str, to: &str) -> String {
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    let b: Vec<&str> = b.iter().map(String::as_str).collect();
    difflib::unified_diff_lineterm(&a, &b, from, to, 3, "\n").concat()
}

fn findings_value(findings: &[privacy::Finding]) -> Value {
    Value::Array(
        findings
            .iter()
            .map(|f| {
                obj(vec![
                    ("kind", s(&f.kind)),
                    (
                        "line",
                        Value::Int(json::Int::Small(i64::try_from(f.line).unwrap_or(i64::MAX))),
                    ),
                ])
            })
            .collect(),
    )
}

/// `legacy_notes(root, env)`: the repo's old path-keyed notes and what moving each into
/// `<root>/.claude/memory/` would do. Writes nothing.
fn legacy_notes(root: &Path, env: &Env, deps: &SetupDeps<'_>) -> Vec<Value> {
    let m = repo_mem(root);
    let home = env.get("HOME");
    let sd = sync_deps(env, deps);
    let mut out = Vec::new();
    for old in memory_repo::legacy_dirs(root, &memory_repo::config_dir(env), env, &RealGit) {
        for (name, data) in sync::legacy_entries(&old) {
            let info = notes::note_info(&name, &data);
            let (findings, mut reason) = sync::promotion_check(&info, &data, home, None, &sd);
            if reason.is_none() && m.is_none() {
                reason = Some("repo memory is a symlink or not a folder".into());
            }
            let mut note = Map::new();
            note.insert("file".into(), s(&name));
            note.insert("name".into(), s(&info.name));
            note.insert("description".into(), s(&info.description));
            note.insert("type".into(), opt_str(info.kind));
            note.insert("source".into(), s(&pstr(&old)));
            note.insert("default".into(), s("personal"));
            // Where `--move-old-notes` would put it (the confirmed, by-type move).
            let plan = sync::plan_auto_memory_note(&name, &data, m.is_some(), home, env, &sd);
            note.insert("destination".into(), s(plan.destination.label()));
            note.insert("target".into(), opt_str(plan.target.clone()));
            // What the move would find under the target name, in the folder it writes to.
            let dest_dir = match plan.destination {
                sync::Destination::Repo => m.clone(),
                sync::Destination::Personal => Some(personal_dir(env)),
                sync::Destination::Nowhere => None,
            };
            let (target_status, target_would) = match (&plan.target, &dest_dir) {
                (Some(t), Some(dir)) => match sync::placement_status(dir, t, &data) {
                    Placement::New => (s("new"), Value::Null),
                    Placement::Identical => (s("identical"), Value::Null),
                    Placement::Conflict => (
                        s("conflict"),
                        s(&sync::side_by_side_name(dir, t, &clock::today_local())),
                    ),
                },
                _ => (Value::Null, Value::Null),
            };
            note.insert("target_status".into(), target_status);
            note.insert("target_would_create".into(), target_would);
            note.insert("findings".into(), findings_value(&findings));
            note.insert("movable".into(), Value::Bool(reason.is_none()));
            if let Some(r) = reason.or(plan.reason).filter(|r| !r.is_empty()) {
                note.insert("reason".into(), Value::Str(r));
            }
            let status = match &m {
                Some(dir) => sync::placement_status(dir, &name, &data),
                None => Placement::New,
            };
            let label = match status {
                Placement::New => "new",
                Placement::Identical => "identical",
                Placement::Conflict => "conflict",
            };
            note.insert("status".into(), s(label));
            let diff = match (status, &m) {
                (Placement::New, _) => note_diff(
                    &[],
                    &diff_lines(&data),
                    "/dev/null",
                    &format!("b/.claude/memory/{name}"),
                ),
                (Placement::Conflict, Some(dir)) => {
                    let would = sync::side_by_side_name(dir, &name, &clock::today_local());
                    // `UnsafeTarget` reads as nothing there.
                    let existing = fsx::read_regular(&dir.join(&name), None).unwrap_or_default();
                    note.insert("would_create".into(), s(&would));
                    note_diff(
                        &diff_lines(&existing),
                        &diff_lines(&data),
                        &format!("a/.claude/memory/{name}"),
                        &format!("b/.claude/memory/{would}"),
                    )
                }
                _ => String::new(),
            };
            note.insert("diff".into(), Value::Str(diff));
            out.push(Value::Object(note));
        }
    }
    out
}

/// `_migrate_legacy(root, env, personal, promote)`: `(migrated, blocked)`.
fn migrate_legacy(
    root: &Path,
    env: &Env,
    personal: &Path,
    promote: &[String],
    deps: &SetupDeps<'_>,
) -> Result<(Value, Value), String> {
    let m = repo_mem(root);
    let ledger = memory_repo::anthology_home(env).join("migrated.json");
    let sd = sync_deps(env, deps);
    let (mut repo, mut pers, mut skipped, mut blocked) = (vec![], vec![], vec![], vec![]);
    for old in memory_repo::legacy_dirs(root, &memory_repo::config_dir(env), env, &RealGit) {
        let res = sync::try_migrate(
            &old,
            m.as_deref(),
            personal,
            Some(&ledger),
            None,
            promote,
            env.get("HOME"),
            &sd,
        )
        .map_err(raised)?;
        let promoted = &res.promoted;
        pers.extend(
            res.copied
                .iter()
                .chain(&res.side_by_side)
                .filter(|n| !promoted.contains(n))
                .cloned(),
        );
        skipped.extend(
            res.skipped
                .iter()
                .filter(|n| !promoted.contains(n))
                .cloned(),
        );
        for (i, (file, reason)) in res.blocked.iter().enumerate() {
            let findings = res.blocked_findings.get(i).map_or(&[][..], Vec::as_slice);
            blocked.push(obj(vec![
                ("file", s(file)),
                ("findings", findings_value(findings)),
                ("reason", s(reason)),
            ]));
        }
        repo.extend(res.promoted);
    }
    if !repo.is_empty()
        && let Some(dir) = &m
    {
        render::regenerate_index(dir, render::DEFAULT_BUDGET, notes::REPO_EXCLUDE)
            .map_err(raised)?;
    }
    let migrated = obj(vec![
        ("repo", strs(&repo)),
        ("personal", strs(&pers)),
        ("skipped", strs(&skipped)),
    ]);
    Ok((migrated, Value::Array(blocked)))
}

/// What apply says about the old auto-memory folders after `--move-old-notes`.
pub const ORIGINALS_KEPT: &str = "the old notes were left in place and never deleted; Claude \
                                  Code's auto memory is off for this repo, so they are no \
                                  longer loaded";

/// `--move-old-notes`, after the user's confirmation: `(migrated, blocked)` as [`migrate_legacy`]
/// reports them, but by type: project, feedback and reference notes go into the repo's memory as
/// `<type>-<slug>.md`, user notes into personal memory. A note the privacy scan refuses, or one
/// without a type, is listed in `blocked` and moved nowhere.
fn move_old_notes(
    root: &Path,
    env: &Env,
    personal: &Path,
    deps: &SetupDeps<'_>,
) -> Result<(Value, Value), String> {
    let m = repo_mem(root);
    let ledger = memory_repo::anthology_home(env).join("migrated.json");
    let sd = sync_deps(env, deps);
    let (mut repo, mut pers, mut skipped, mut blocked) = (vec![], vec![], vec![], vec![]);
    for old in memory_repo::legacy_dirs(root, &memory_repo::config_dir(env), env, &RealGit) {
        let res = sync::try_move_auto_memory(
            &old,
            m.as_deref(),
            personal,
            Some(&ledger),
            None,
            env.get("HOME"),
            env,
            &sd,
        )
        .map_err(raised)?;
        for (i, (file, reason)) in res.blocked.iter().enumerate() {
            let findings = res.blocked_findings.get(i).map_or(&[][..], Vec::as_slice);
            blocked.push(obj(vec![
                ("file", s(file)),
                ("findings", findings_value(findings)),
                ("reason", s(reason)),
            ]));
        }
        repo.extend(res.repo);
        pers.extend(res.personal);
        skipped.extend(res.skipped);
    }
    if !repo.is_empty()
        && let Some(dir) = &m
    {
        render::regenerate_index(dir, render::DEFAULT_BUDGET, notes::REPO_EXCLUDE)
            .map_err(raised)?;
    }
    let migrated = obj(vec![
        ("repo", strs(&repo)),
        ("personal", strs(&pers)),
        ("skipped", strs(&skipped)),
    ]);
    Ok((migrated, Value::Array(blocked)))
}

/// Why `--move-old-notes` cannot be honored (checked before anything is written).
fn move_notes_error(
    promote: &[String],
    skip_approve: bool,
    cwd: &Path,
    env: &Env,
    deps: &SetupDeps<'_>,
) -> Option<String> {
    if skip_approve {
        return Some(
            "--move-old-notes moves notes into this repo's memory, which needs the repo approved; \
             it cannot be combined with --skip-approve. Nothing was written."
                .into(),
        );
    }
    if !promote.is_empty() {
        return Some(
            "--move-old-notes already chooses where each note goes, by type; it cannot be \
             combined with --promote. Nothing was written."
                .into(),
        );
    }
    if repo_info(cwd, env, deps).is_none() {
        return Some(
            "--move-old-notes needs a git repo (this folder is not one). Nothing was written."
                .into(),
        );
    }
    None
}

/// `_promote_error(promote, skip_approve, cwd, env)`: why `--promote` cannot be honored
/// (checked before anything is written).
fn promote_error(
    promote: &[String],
    skip_approve: bool,
    cwd: &Path,
    env: &Env,
    deps: &SetupDeps<'_>,
) -> Option<String> {
    if promote.is_empty() {
        return None;
    }
    if skip_approve {
        return Some(
            "--promote moves notes into this repo's memory, which needs the repo approved; it \
             cannot be combined with --skip-approve. Nothing was written."
                .into(),
        );
    }
    let Some((root, _)) = repo_info(cwd, env, deps) else {
        return Some(
            "--promote needs a git repo (this folder is not one). Nothing was written.".into(),
        );
    };
    let listed: BTreeSet<String> = legacy_notes(&root, env, deps)
        .iter()
        .filter_map(|n| n.as_object()?.get("file")?.as_str().map(String::from))
        .collect();
    let unknown: BTreeSet<&str> = promote
        .iter()
        .map(String::as_str)
        .filter(|p| !listed.contains(*p))
        .collect();
    if unknown.is_empty() {
        return None;
    }
    let names: Vec<&str> = unknown.into_iter().collect();
    Some(format!(
        "--promote takes the file name of one of this repo's legacy notes \
         (memory.legacy_notes in the preview); not one: {}. Nothing was written.",
        names.join(", ")
    ))
}

// --- the repo's own auto memory switch ------------------------------------------------------

/// The key setup adds to an approved repo's `.claude/settings.json` (with `attribution`, below):
/// with the repo's memory (`.claude/memory/`) in force, Claude Code's built-in auto memory must
/// not run beside it. The user-wide settings.json is never used for this.
pub const AUTO_MEMORY_KEY: &str = "autoMemoryEnabled";
/// state.json's record of these edits, so `remove` can undo them:
/// `{<repo root>: {"ops": [<settings record>, ...], "created": <bool>}}`.
const REPO_SETTINGS_STATE: &str = "repo_settings";

fn auto_memory_op() -> settings::Op {
    settings::Op::Set {
        path: vec![AUTO_MEMORY_KEY.to_string()],
        value: Value::Bool(false),
        tag: None,
    }
}

/// Claude Code's own setting for the trailer and line it adds to commits and PRs (an empty string
/// hides that part). Setup writes it next to `autoMemoryEnabled`: without it, Claude Code's
/// instructions make the model add an attribution the no-attribution hook then has to deny.
pub const ATTRIBUTION_KEY: &str = "attribution";
/// The two parts of `attribution` setup turns off.
const ATTRIBUTION_PARTS: [&str; 2] = ["commit", "pr"];
/// The preview's and apply's `user_scope`: setup leaves the user-wide settings alone for this.
pub const ATTRIBUTION_USER_SCOPE: &str = "Attribution is turned off for this repo only. To turn it off in every repo, add {\"attribution\": {\"commit\": \"\", \"pr\": \"\"}} to ~/.claude/settings.json by hand; setup does not change your user-wide settings for this.";

fn attribution_op(part: &str) -> settings::Op {
    settings::Op::Set {
        path: vec![ATTRIBUTION_KEY.to_string(), part.to_string()],
        value: s(""),
        tag: None,
    }
}

/// The attribution ops setup may add to a repo's settings `text`, and a note for each key it
/// leaves alone: a value the user set (anything but an empty string) is never overwritten, and
/// neither is an `attribution` that is not an object. Text that does not parse gives every op; the
/// reconcile that follows reports the parse error.
fn attribution_ops(text: &str) -> (Vec<settings::Op>, Vec<String>) {
    let doc = json::loads(text).ok();
    let existing = doc
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|m| m.get(ATTRIBUTION_KEY));
    let mut ops = Vec::new();
    let mut notes = Vec::new();
    match existing {
        None => ops.extend(ATTRIBUTION_PARTS.iter().map(|p| attribution_op(p))),
        Some(Value::Object(parts)) if parts.is_empty() => notes.push(format!(
            "{ATTRIBUTION_KEY} is already set in this file (an empty object); left as it is"
        )),
        Some(Value::Object(parts)) => {
            for part in ATTRIBUTION_PARTS {
                match parts.get(part) {
                    None => ops.push(attribution_op(part)),
                    Some(Value::Str(v)) if v.is_empty() => ops.push(attribution_op(part)),
                    Some(_) => notes.push(format!(
                        "{ATTRIBUTION_KEY}.{part} is already set in this file; left as it is"
                    )),
                }
            }
        }
        Some(_) => notes.push(format!(
            "{ATTRIBUTION_KEY} is already set in this file and is not an object; left as it is"
        )),
    }
    (ops, notes)
}

/// A note when the user-wide settings.json sets `attribution` too: the repo's own value wins in
/// that repo (project settings rank above user settings). The file is only read, never written;
/// one that cannot be read or parsed gives no note.
fn user_attribution_note(env: &Env) -> Option<String> {
    let text = read_repo_settings(&settings::settings_path(env))
        .ok()
        .flatten()?;
    json::loads(&text).ok()?.as_object()?.get(ATTRIBUTION_KEY)?;
    Some(format!(
        "{ATTRIBUTION_KEY} is also set in your user-wide settings.json; in this repo the repo's value takes precedence. That file is only read, never changed"
    ))
}

fn repo_settings_path(root: &Path) -> PathBuf {
    root.join(".claude").join("settings.json")
}

/// What setup would write into one repo's `.claude/settings.json`.
struct RepoPlan {
    path: PathBuf,
    text: String,
    new_text: String,
    diff: String,
    stored: Vec<Value>,
    /// The keys it leaves as the user set them, and the user-wide `attribution` it reads.
    notes: Vec<String>,
}

/// The preview's and apply's report on a repo's settings file: what the plan does, the
/// `user_scope` note, and `notes` when a user's value was left alone.
fn repo_plan_report(plan: &RepoPlan, changed: bool) -> Value {
    let mut fields = vec![
        ("path", s(&pstr(&plan.path))),
        ("changed", Value::Bool(changed)),
        ("diff", s(&plan.diff)),
        ("user_scope", s(ATTRIBUTION_USER_SCOPE)),
    ];
    if !plan.notes.is_empty() {
        fields.push((
            "notes",
            Value::Array(plan.notes.iter().map(|n| s(n)).collect()),
        ));
    }
    obj(fields)
}

/// The repo edits state.json holds, by repo root.
fn recorded_repo_settings(env: &Env) -> Map {
    state::read(env)
        .get(REPO_SETTINGS_STATE)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// The records of the ops earlier runs made in `root`'s settings.json.
fn recorded_ops(recorded: &Map, root: &Path) -> Result<Vec<Value>, String> {
    let ops = recorded
        .get(&pstr(root))
        .and_then(Value::as_object)
        .and_then(|entry| entry.get("ops"));
    settings::stored_ops(ops).map_err(raise_text)
}

/// Why a repo's settings.json is not touched, or `None` when it may be: `.claude` or the file
/// itself must not be a symlink (a repo could point it anywhere), and the file must be a plain
/// file.
fn repo_settings_unsafe(root: &Path) -> Option<String> {
    let claude = root.join(".claude");
    if unsafe_dir(&claude) {
        return Some(".claude is a symlink or not a folder; left untouched".into());
    }
    let path = repo_settings_path(root);
    if is_symlink(&path) {
        return Some(".claude/settings.json is a symlink; left untouched".into());
    }
    if lexists(&path) && !path.is_file() {
        return Some(".claude/settings.json is not a file; left untouched".into());
    }
    None
}

/// The most a repo's `.claude/settings.json` may hold: the file comes from the repo, so a clone
/// controls it, and setup would read all of it into memory and parse it.
pub const MAX_REPO_SETTINGS_BYTES: u64 = 1024 * 1024;

/// The repo's settings.json text, read with a cap: `None` when it does not exist, `Err` (a
/// reason) when it is too large, not UTF-8 or unreadable.
fn read_repo_settings(path: &Path) -> Result<Option<String>, String> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot be read ({e})")),
    };
    let mut bytes = Vec::new();
    file.take(MAX_REPO_SETTINGS_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cannot be read ({e})"))?;
    if bytes.len() as u64 > MAX_REPO_SETTINGS_BYTES {
        return Err(format!(
            "is too large (over {} KiB)",
            MAX_REPO_SETTINGS_BYTES / 1024
        ));
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "is not valid UTF-8".into())
}

/// `_settings_plan` for a repo: the key merged into what the file holds. `Err` is the reason the
/// file is left alone (an unreadable, oversized or non-JSON file is never overwritten).
fn repo_settings_plan(root: &Path, env: &Env) -> Result<RepoPlan, String> {
    if let Some(why) = repo_settings_unsafe(root) {
        return Err(why);
    }
    let path = repo_settings_path(root);
    let text = read_repo_settings(&path)
        .map(Option::unwrap_or_default)
        .map_err(|e| format!(".claude/settings.json {e}; left untouched"))?;
    let previous = recorded_ops(&recorded_repo_settings(env), root)?;
    let (attribution, mut notes) = attribution_ops(&text);
    notes.extend(user_attribution_note(env));
    let mut desired = vec![auto_memory_op()];
    desired.extend(attribution);
    let (new_text, diff, stored) =
        settings::reconcile(&text, &desired, &previous).map_err(|m| match classify(m) {
            Refusal::Caught(t) | Refusal::Raised(t) => format!("{t}; left untouched"),
        })?;
    Ok(RepoPlan {
        path,
        text,
        new_text,
        diff,
        stored,
        notes,
    })
}

fn repo_settings_skipped(root: &Path, why: &str) -> Value {
    obj(vec![
        ("path", s(&pstr(&repo_settings_path(root)))),
        ("skipped", s(why)),
    ])
}

/// The preview's `memory.repo.auto_memory`: what setup would change in the repo's settings.json.
fn repo_settings_preview(root: &Path, env: &Env) -> Value {
    match repo_settings_plan(root, env) {
        Ok(plan) => repo_plan_report(&plan, plan.new_text != plan.text),
        Err(why) => repo_settings_skipped(root, &why),
    }
}

/// The preview's `union_attrs` note: the rule only helps a merge that can see it.
pub const UNION_ATTRS_NOTE: &str = "Commit .gitattributes. A merge only unions the index files in a checkout that has this rule, so a worktree or clone made from a commit without it still conflicts. GitHub's merge button ignores the rule; merge locally, or rebuild a conflicted index with `anthology-mem reindex`.";

/// The preview's `memory.repo.union_attrs`: the `.gitattributes` change approving the repo makes,
/// so the generated `MEMORY.md` indexes merge by keeping both sides' lines. A symlinked or special
/// `.gitattributes` has nothing to show (apply leaves it alone and reports it).
fn union_attrs_preview(root: &Path) -> Value {
    let path = root.join(".gitattributes");
    match memory_approve::plan_union_attrs(root) {
        Ok(plan) => {
            let from = if lexists(&path) {
                "a/.gitattributes"
            } else {
                "/dev/null"
            };
            let diff = note_diff(
                &diff_lines(plan.existing.as_bytes()),
                &diff_lines(plan.updated().as_bytes()),
                from,
                "b/.gitattributes",
            );
            obj(vec![
                ("path", s(&pstr(&path))),
                ("changed", Value::Bool(!plan.missing.is_empty())),
                ("diff", Value::Str(diff)),
                ("note", s(UNION_ATTRS_NOTE)),
            ])
        }
        Err(e) => obj(vec![
            ("path", s(&pstr(&path))),
            ("skipped", Value::Str(exc_text(&e))),
        ]),
    }
}

/// Apply's step for an approved repo: record the edit in state.json first (so `remove` can always
/// undo it), then write the merged file.
fn apply_repo_settings(root: &Path, env: &Env, deps: &SetupDeps<'_>) -> Result<Value, String> {
    let plan = match repo_settings_plan(root, env) {
        Ok(p) => p,
        Err(why) => return Ok(repo_settings_skipped(root, &why)),
    };
    let changed = plan.new_text != plan.text;
    if !plan.stored.is_empty() {
        let mut recorded = recorded_repo_settings(env);
        let key = pstr(root);
        let was_created = recorded
            .get(&key)
            .and_then(Value::as_object)
            .and_then(|entry| entry.get("created"))
            .is_some_and(truthy);
        let created = was_created || !lexists(&plan.path);
        recorded.insert(
            key,
            obj(vec![
                ("ops", Value::Array(plan.stored.clone())),
                ("created", Value::Bool(created)),
            ]),
        );
        (deps.state_write)(
            env,
            vec![(REPO_SETTINGS_STATE.into(), Value::Object(recorded))],
        )
        .map_err(raised)?;
    }
    if changed {
        (deps.settings_write)(&plan.path, &plan.new_text).map_err(raised)?;
    }
    Ok(repo_plan_report(&plan, changed))
}

/// What `remove` does to one repo's settings.json.
struct RepoRevert {
    root: String,
    path: PathBuf,
    new_text: String,
    diff: String,
    /// Take the file away: setup created it and nothing else is left in it.
    delete: bool,
    /// Why the file is left alone (or has nothing to revert).
    note: Option<String>,
    changed: bool,
}

/// `remove`'s plan for every repo setup edited, from state.json. A repo whose file is gone has
/// nothing to revert; one that cannot be reverted is left alone and reported, and never stops
/// the rest of the removal.
fn repo_settings_reverts(env: &Env) -> Vec<RepoRevert> {
    let mut out = Vec::new();
    for (root, entry) in recorded_repo_settings(env).iter() {
        let path = repo_settings_path(Path::new(root));
        let mut revert = RepoRevert {
            root: root.to_string(),
            path: path.clone(),
            new_text: String::new(),
            diff: String::new(),
            delete: false,
            note: None,
            changed: false,
        };
        let plan = || -> Result<Option<(String, String, String)>, String> {
            if let Some(why) = repo_settings_unsafe(Path::new(root)) {
                return Err(why);
            }
            let Some(text) =
                read_repo_settings(&path).map_err(|e| format!(".claude/settings.json {e}"))?
            else {
                return Ok(None);
            };
            let ops = settings::stored_ops(entry.as_object().and_then(|e| e.get("ops")))
                .map_err(raise_text)?;
            let (new_text, diff) = settings::revert_with_diff(&text, &ops).map_err(raise_text)?;
            Ok(Some((text, new_text, diff)))
        };
        match plan() {
            Ok(None) => revert.note = Some("nothing to revert: the file is gone".into()),
            Ok(Some((text, new_text, diff))) => {
                revert.changed = new_text != text;
                revert.delete = revert.changed
                    && settings::is_blank(&new_text)
                    && entry
                        .as_object()
                        .and_then(|e| e.get("created"))
                        .is_some_and(truthy);
                revert.new_text = new_text;
                revert.diff = diff;
            }
            Err(why) => revert.note = Some(format!("left in place: {why}")),
        }
        out.push(revert);
    }
    out
}

fn repo_reverts_value(reverts: &[RepoRevert]) -> Value {
    Value::Array(
        reverts
            .iter()
            .map(|r| {
                let mut m = vec![
                    ("root", s(&r.root)),
                    ("path", s(&pstr(&r.path))),
                    ("changed", Value::Bool(r.changed)),
                    ("diff", s(&r.diff)),
                ];
                if let Some(n) = &r.note {
                    m.push(("note", s(n)));
                }
                obj(m)
            })
            .collect(),
    )
}

// --- command preflight and bounded approval cache --------------------------------------------

/// The state.json key holding the bounded approval cache the preflight keeps.
pub const PREFLIGHT_CACHE_KEY: &str = "perm_approval_cache";
/// Most command shapes the cache keeps. Once full, the oldest entry is dropped so the file stays
/// small; a later identical shape starts a fresh entry.
pub const PREFLIGHT_CACHE_CAP: usize = 64;
/// Delete verbs the classifier recognizes. These are shell vocabulary, not a project's tools: a
/// delete is the one shape where a broad allow rule is unsafe, so the preflight offers a narrow
/// rule naming only the literal paths instead.
pub const DELETE_VERBS: [&str; 3] = ["rm", "rmdir", "unlink"];
/// Path fragments and flags whose presence marks a line as likely to meet a built-in Claude Code
/// deny. They are generic safety markers, not names of a project's CI tools. A shape that carries
/// one of these is never cached and never offered a shim.
pub const DENIAL_MARKERS: [&str; 8] = [
    ".ssh/",
    ".aws/",
    ".gnupg/",
    "/etc/shadow",
    "id_rsa",
    ".env",
    "--force",
    "| sh",
];

/// What the preflight makes of a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandPreflight {
    /// `"delete"`, `"denial"` or `"other"`: the class of the line.
    pub kind: &'static str,
    /// A stable key for this shape (the first 16 hex digits of its sha256).
    pub shape: String,
    /// The narrow, literal-path permission rule for a delete; `None` for every other class.
    pub shim: Option<String>,
    /// The reason shown in the result.
    pub detail: String,
    /// Whether this shape may be put in the approval cache. Denials and deletes with a
    /// non-literal target are never cached.
    pub cacheable: bool,
}

/// Characters that make a path non-literal: a glob, a variable, a command substitution, a tilde,
/// a brace or a backslash. A shim is only offered for paths built from plain text.
fn non_literal(ch: char) -> bool {
    matches!(
        ch,
        '*' | '?' | '$' | '`' | '~' | '{' | '}' | '[' | ']' | '\\'
    )
}

/// Normalizes a command line to a stable shape: leading and repeated whitespace collapse, but the
/// words and their order are kept. The shape is hashed so the cache never stores the raw line.
fn shape_key(line: &str) -> String {
    let normalized: Vec<&str> = line.split_whitespace().collect();
    let digest = sha256(&normalized.join(" "));
    digest[..16].to_string()
}

/// Whether a token is a literal path a shim may name. Options (including combined short flags)
/// are skipped, `--` ends option parsing, and anything with a wildcard, variable or substitution
/// is refused.
fn literal_path(token: &str) -> bool {
    !token.is_empty() && !token.starts_with('-') && !token.chars().any(non_literal)
}

/// [`classify_command`] for a line already split into words. The first word may be a path to a
/// delete program; only its file name is compared.
fn classify_words(words: &[&str]) -> CommandPreflight {
    let shape = shape_key(&words.join(" "));
    let line = words.join(" ");
    let lower = pystr::lower(&line);
    let marker = DENIAL_MARKERS.iter().find(|m| lower.contains(**m));
    let verb = words
        .first()
        .map(|w| w.rsplit('/').next().unwrap_or(w))
        .unwrap_or_default();
    let is_delete = DELETE_VERBS.contains(&verb);
    if let Some(m) = marker {
        return CommandPreflight {
            kind: "denial",
            shape,
            shim: None,
            detail: format!(
                "this line matches a built-in Claude Code deny marker ({m}); it is never \
                 approved by the preflight and never cached"
            ),
            cacheable: false,
        };
    }
    if is_delete {
        let operands: Vec<&str> = words
            .iter()
            .skip(1)
            .scan(false, |ended, w| {
                if *ended {
                    Some(Some(*w))
                } else if *w == "--" {
                    *ended = true;
                    Some(None)
                } else if w.starts_with('-') {
                    Some(None)
                } else {
                    Some(Some(*w))
                }
            })
            .flatten()
            .collect();
        if operands.is_empty() {
            return CommandPreflight {
                kind: "denial",
                shape,
                shim: None,
                detail: "a delete with no literal target is likely to be denied; nothing is \
                         offered or cached"
                    .into(),
                cacheable: false,
            };
        }
        if operands.iter().all(|p| literal_path(p)) {
            let shim = format!("Bash({verb} -- {})", operands.join(" "));
            return CommandPreflight {
                kind: "delete",
                shape,
                shim: Some(shim.clone()),
                detail: format!(
                    "a delete of literal paths only; a narrow rule ({shim}) is offered instead of \
                     a broad permission"
                ),
                cacheable: true,
            };
        }
        return CommandPreflight {
            kind: "denial",
            shape,
            shim: None,
            detail: "a delete with a glob, variable or substitution is likely to be denied; no \
                     narrow rule can be built from it and it is never cached"
                .into(),
            cacheable: false,
        };
    }
    CommandPreflight {
        kind: "other",
        shape,
        shim: None,
        detail: "no approval decision: the line is not a delete and matches no deny marker".into(),
        cacheable: false,
    }
}

/// [`classify_command`] for one command line. The classifier is pure and reads nothing: it sees
/// only the shape of the line, never the machine or the repo.
pub fn classify_command(line: &str) -> CommandPreflight {
    let words: Vec<&str> = line.split_whitespace().collect();
    classify_words(&words)
}

/// The bounded approval cache in state.json. A missing, unreadable or oddly shaped cache is empty;
/// the next approval rewrites it.
pub fn approval_cache(env: &Env) -> Map {
    let st = state::read(env);
    let Some(Value::Object(cache)) = st.get(PREFLIGHT_CACHE_KEY) else {
        return Map::new();
    };
    cache.clone()
}

/// Whether a shape is already in the cache: the approval was recorded once and need not be asked
/// again in bypass or auto mode. The count is kept so a repeated approval does not grow a single
/// entry without bound.
pub fn is_cached(env: &Env, shape: &str) -> bool {
    approval_cache(env).contains_key(shape)
}

/// Adds a shape to the cache with [`PREFLIGHT_CACHE_CAP`] as its hard limit. The entries map to
/// the number of times the approval was confirmed; the oldest entry is dropped when the cache is
/// full. Returns the new cache.
pub fn record_shape(env: &Env, shape: &str) -> Map {
    let mut cache = approval_cache(env);
    let count = cache
        .get(shape)
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .saturating_add(1);
    cache.insert(shape.into(), Value::Int(json::Int::Small(count.min(127))));
    while cache.len() > PREFLIGHT_CACHE_CAP {
        let oldest = cache.iter().next().map(|(k, _)| k.to_string());
        if let Some(first) = oldest {
            cache.remove(&first);
        }
    }
    cache
}

/// The preflight's answer for one command line: its class, whether an approval is already cached,
/// and the narrow rule offered for a delete. With `record`, a cacheable shape is written to
/// state.json, bounded by [`PREFLIGHT_CACHE_CAP`]. Nothing is ever cached for a denial.
pub fn preflight(
    env: &Env,
    deps: &SetupDeps<'_>,
    line: &str,
    mode: &str,
    record: bool,
) -> Result<Value, PyExc> {
    let result = classify_command(line);
    let cached = is_cached(env, &result.shape);
    if record && result.cacheable {
        let cache = record_shape(env, &result.shape);
        (deps.state_write)(
            env,
            vec![(PREFLIGHT_CACHE_KEY.into(), Value::Object(cache))],
        )?;
    }
    // A cached approval answers only in the modes where the engine would otherwise ask again.
    let approved = cached && matches!(mode, "bypass" | "auto");
    Ok(obj(vec![
        ("kind", s(result.kind)),
        ("shape", s(&result.shape)),
        ("cached", Value::Bool(cached)),
        ("approved", Value::Bool(approved)),
        ("shim", opt_str(result.shim)),
        ("detail", s(&result.detail)),
    ]))
}

/// The one-step approval for an unapproved repo: the generic approval mechanism, with the repo
/// at `cwd` resolved by setup's own seam. Nothing about memory notes is implemented here.
pub fn approve_repo(cwd: Option<&Path>, env: &Env, deps: &SetupDeps<'_>) -> Result<Value, PyExc> {
    let cwd = effective_cwd(cwd).map_err(PyExc::ValueError)?;
    let Some((root, _)) = repo_info(&cwd, env, deps) else {
        return Ok(obj(vec![
            ("ok", Value::Bool(false)),
            ("error", s("not a git repo; there is nothing to approve")),
        ]));
    };
    match (deps.memory.approve)(&root, env) {
        Ok(key) => Ok(obj(vec![
            ("ok", Value::Bool(true)),
            ("root", s(&pstr(&root))),
            ("approved_key", s(&key)),
        ])),
        Err(e) => Err(e),
    }
}

// --- commands -------------------------------------------------------------------------------

/// The result for an exception that reached the top: what `main` prints.
fn result_or_error(r: Result<Value, String>) -> Value {
    r.unwrap_or_else(|e| refused(&e))
}

/// `preview(plugin_root, cwd, env)`: what setup would do; writes nothing.
pub fn preview(plugin_root: &Path, cwd: Option<&Path>, env: &Env, deps: &SetupDeps) -> Value {
    result_or_error(try_preview(plugin_root, cwd, env, deps))
}

fn try_preview(
    plugin_root: &Path,
    cwd: Option<&Path>,
    env: &Env,
    deps: &SetupDeps<'_>,
) -> Result<Value, String> {
    if unsupported(deps) {
        return Ok(obj(vec![
            ("supported", Value::Bool(false)),
            ("message", s(REFUSAL)),
        ]));
    }
    let cwd = effective_cwd(cwd)?;
    let data_dir = data_dir(env);
    let path = settings::settings_path(env);
    let text = read_settings(&path)?;
    let mut st = Map::new();
    st.insert("path".into(), s(&pstr(&path)));
    st.insert("sha256".into(), s(&sha256(&text)));
    st.insert("bypass_note".into(), s(settings::BYPASS_NOTE));
    let mut new_text = None;
    match settings_plan(plugin_root, env, false) {
        Ok(plan) => {
            st.insert("changed".into(), Value::Bool(plan.new_text != text));
            st.insert("diff".into(), Value::Str(plan.diff));
            new_text = Some(plan.new_text);
        }
        Err(Refusal::Caught(m)) => {
            st.insert("changed".into(), Value::Bool(false));
            st.insert("diff".into(), s(""));
            st.insert("error".into(), Value::Str(m));
        }
        Err(Refusal::Raised(m)) => return Err(m),
    }
    let info = repo_info(&cwd, env, deps);
    let repo = match &info {
        None => {
            let mut fields = vec![("skipped", s("not a git repo"))];
            fields.extend(repos_below_fields(&cwd));
            obj(fields)
        }
        Some((root, key)) => {
            let approved = memory_approve::is_approved(key, env);
            let mut fields = vec![
                ("root", s(&pstr(root))),
                ("key", s(key)),
                ("approved", Value::Bool(approved)),
                ("union_attrs", union_attrs_preview(root)),
                ("auto_memory", repo_settings_preview(root, env)),
            ];
            // The one-step path from a setup (or doctor) message to the generic approval
            // mechanism. Shown only while the repo is unapproved.
            if !approved {
                let root_arg = pstr(root);
                let cwd_arg = cwd
                    .as_os_str()
                    .to_str()
                    .filter(|p| !p.is_empty())
                    .unwrap_or(root_arg.as_str());
                fields.push((
                    "approval_command",
                    s(&format!("anthology setup approve --cwd {cwd_arg}")),
                ));
            }
            obj(fields)
        }
    };
    let rules_preview = info.as_ref().map(|(root, _)| project_rules_preview(root));
    let legacy = info
        .map(|(root, _)| legacy_notes(&root, env, deps))
        .unwrap_or_default();
    let model = subagent_model(env, &cwd, new_text.as_deref())?;
    let personal = personal_dir(env);
    let (installed, installed_state) = (deps.doctor.installed_plugins_state)(env);
    let guard = guardrails_root(plugin_root, env);
    let mut out = obj(vec![
        ("supported", Value::Bool(true)),
        (
            "doctor",
            obj(vec![(
                "checks",
                (deps.doctor.checks)(env, plugin_root, &cwd),
            )]),
        ),
        (
            "duplicates",
            (deps.doctor.find_duplicates)(installed.as_ref()),
        ),
        ("installed_plugins", s(installed_state)),
        ("atl", atl_preview(plugin_root, data_dir.as_deref(), deps)),
        ("legacy_rtk", legacy_preview(env)),
        ("settings", Value::Object(st)),
        ("subagent_model", model),
        (
            "memory",
            obj(vec![
                ("repo", repo),
                ("personal_dir", s(&pstr(&personal))),
                ("personal_exists", Value::Bool(personal.is_dir())),
                ("legacy_notes", Value::Array(legacy)),
            ]),
        ),
        (
            "guard_binary",
            obj(vec![("root", opt_str(guard.map(|g| pstr(&g))))]),
        ),
    ]);
    if let (Some(rules), Value::Object(fields)) = (rules_preview, &mut out) {
        fields.insert("project_rules".into(), rules);
    }
    Ok(out)
}

/// The preview's `project_rules` for the repo at `root`: the files every Anthology agent reads
/// first there (repo-relative), the `rules` the repo sets (`null` when unset or not a list), the
/// place for a new rules file, and the agent choice (`anthology`, `project` or `per-job`).
fn project_rules_preview(root: &Path) -> Value {
    let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let files: Vec<String> = project_rules::rules_files(root)
        .iter()
        .filter_map(|f| {
            f.strip_prefix(&canonical)
                .ok()?
                .to_str()
                .map(str::to_string)
        })
        .collect();
    // Only the entries an agent would be sent: the file's own text is not echoed back, the
    // ones that do not qualify are counted. `null` means no `rules` key (the default file is
    // read); a key that is not a list holds no entries.
    let (rules, rejected) = match project::config(root)
        .as_ref()
        .and_then(|c| c.get(project_rules::RULES_KEY))
    {
        None => (Value::Null, 0),
        Some(Value::Array(items)) => {
            let mut names: Vec<String> = Vec::new();
            let mut rejected = 0_i64;
            for item in items {
                // An entry past the cap is not sent either, so it counts with the rejected ones.
                match item.as_str() {
                    Some(rel)
                        if names.len() < project_rules::MAX_RULE_ENTRIES
                            && project_rules::rules_entry_ok(root, rel) =>
                    {
                        names.push(rel.to_string());
                    }
                    _ => rejected += 1,
                }
            }
            (strs(&names), rejected)
        }
        Some(_) => (Value::Array(Vec::new()), 0),
    };
    let agents = match project::agent_choice_in(root) {
        Some(AgentChoice::Project) => "project",
        Some(AgentChoice::PerJob(_)) => "per-job",
        _ => "anthology",
    };
    obj(vec![
        ("files", strs(&files)),
        ("rules", rules),
        ("rules_rejected", Value::Int(json::Int::Small(rejected))),
        ("default_path", s(project_rules::DEFAULT_RULES_REL)),
        ("agents", s(agents)),
    ])
}

/// What `--rules` and `--agents` write to the repo's `.claude/anthology.json` once apply has
/// approved the repo: `{"changed": bool}`, or `{"skipped": reason}` and nothing written.
fn apply_project_rules(
    cwd: Option<&Path>,
    rules: &[String],
    agents: Option<&str>,
    env: &Env,
    deps: &SetupDeps<'_>,
) -> Value {
    let skipped = |why: &str| obj(vec![("skipped", s(why))]);
    let Ok(cwd) = effective_cwd(cwd) else {
        return skipped("the current folder cannot be read");
    };
    let Some((root, _)) = repo_info(&cwd, env, deps) else {
        return skipped("not a git repo");
    };
    let mut wanted = Vec::new();
    if !rules.is_empty() {
        wanted.push((project_rules::RULES_KEY, strs(rules)));
    }
    if let Some(choice) = agents {
        wanted.push((project::AGENTS_KEY, s(choice)));
    }
    // `changed` is what was written so far, so a failure after the first write says so.
    let mut changed = false;
    for (key, value) in wanted {
        match project_rules::write_setting(&root, key, value) {
            Ok(c) => changed |= c,
            Err(why) => {
                return obj(vec![
                    ("changed", Value::Bool(changed)),
                    ("skipped", s(&why)),
                ]);
            }
        }
    }
    obj(vec![("changed", Value::Bool(changed))])
}

/// Why the `--rules` values cannot be written, or `None` when they can. Checked before anything
/// is applied: a value goes into a file every agent is told to read, so it must be a plain
/// repo-relative path ([`project_rules::rules_entry_ok`]) and valid UTF-8. A refused value is
/// shown escaped, cut short, and never as raw text.
fn rules_problem(
    cwd: Option<&Path>,
    rules: &[OsString],
    env: &Env,
    deps: &SetupDeps<'_>,
) -> Option<String> {
    if rules.is_empty() {
        return None;
    }
    let most = project_rules::MAX_RULE_ENTRIES;
    if rules.len() > most {
        return Some(format!(
            "--rules: at most {most} files (CLAUDE.md is always read as well)"
        ));
    }
    let base = effective_cwd(cwd).ok()?;
    let base = repo_info(&base, env, deps).map_or(base, |(root, _)| root);
    let refused: Vec<String> = rules
        .iter()
        .filter(|r| {
            r.to_str()
                .is_none_or(|rel| !project_rules::rules_entry_ok(&base, rel))
        })
        .map(|r| {
            let shown: String = r.to_string_lossy().chars().take(80).collect();
            format!(
                "\"{}\"",
                shown.escape_default().to_string().replace('`', "\\u{60}")
            )
        })
        .collect();
    (!refused.is_empty()).then(|| {
        format!(
            "--rules: each value must be a plain path inside the repo (no `..`, no leading \
             slash, at most {} bytes, not a link that leaves the repo, a folder or a file \
             over {} bytes): {}",
            project_rules::MAX_RULE_LEN,
            project_rules::MAX_RULES_BYTES,
            refused.join(", ")
        )
    })
}

/// `apply(plugin_root, expect_sha256, cwd, skip_approve, env, promote)`: apply the previewed
/// setup. `promote` names legacy notes (bare file names from the preview's
/// `memory.legacy_notes`) to move into the repo's memory instead of personal memory.
pub fn apply(
    plugin_root: &Path,
    expect_sha256: &str,
    cwd: Option<&Path>,
    skip_approve: bool,
    env: &Env,
    promote: &[String],
    deps: &SetupDeps,
) -> Value {
    apply_with(
        plugin_root,
        expect_sha256,
        cwd,
        skip_approve,
        env,
        promote,
        false,
        deps,
    )
}

/// [`apply`] with `remove_subagent_model` (only when the user said yes): also drop
/// `env.CLAUDE_CODE_SUBAGENT_MODEL` from settings.json, recorded so `remove` restores it.
#[allow(clippy::too_many_arguments)] // Python's keyword arguments
pub fn apply_with(
    plugin_root: &Path,
    expect_sha256: &str,
    cwd: Option<&Path>,
    skip_approve: bool,
    env: &Env,
    promote: &[String],
    remove_subagent_model: bool,
    deps: &SetupDeps,
) -> Value {
    apply_full(
        plugin_root,
        expect_sha256,
        cwd,
        skip_approve,
        env,
        promote,
        remove_subagent_model,
        false,
        deps,
    )
}

/// [`apply_with`] with `move_old_notes` (only when the user said yes): move the notes Claude
/// Code's auto memory saved for this repo by type, instead of copying them all into personal
/// memory. It cannot be combined with `promote` or `skip_approve`.
#[allow(clippy::too_many_arguments)] // Python's keyword arguments
pub fn apply_full(
    plugin_root: &Path,
    expect_sha256: &str,
    cwd: Option<&Path>,
    skip_approve: bool,
    env: &Env,
    promote: &[String],
    remove_subagent_model: bool,
    move_old_notes: bool,
    deps: &SetupDeps,
) -> Value {
    result_or_error(try_apply(
        plugin_root,
        expect_sha256,
        cwd,
        skip_approve,
        env,
        promote,
        remove_subagent_model,
        move_old_notes,
        deps,
    ))
}

#[allow(clippy::too_many_arguments)] // Python's keyword arguments
fn try_apply(
    root: &Path,
    expect: &str,
    cwd: Option<&Path>,
    skip_approve: bool,
    env: &Env,
    promote: &[String],
    remove_model: bool,
    move_notes: bool,
    deps: &SetupDeps<'_>,
) -> Result<Value, String> {
    if unsupported(deps) {
        return Ok(obj(vec![
            ("ok", Value::Bool(false)),
            ("unsupported", Value::Bool(true)),
            ("error", s(REFUSAL)),
        ]));
    }
    let cwd = effective_cwd(cwd)?;
    if move_notes && let Some(r) = move_notes_error(promote, skip_approve, &cwd, env, deps) {
        return Ok(refused(&r));
    }
    if let Some(r) = promote_error(promote, skip_approve, &cwd, env, deps) {
        return Ok(refused(&r));
    }
    let mut warnings: Vec<String> = Vec::new();
    let path = settings::settings_path(env);
    // Check 1 of 3: nothing is downloaded for a stale preview or a bad plan.
    if sha256(&read_settings(&path)?) != expect {
        return Ok(refused(CHANGED_SINCE_PREVIEW));
    }
    match settings_plan(root, env, remove_model) {
        Ok(_) => {}
        Err(Refusal::Caught(m)) => return Ok(refused(&m)),
        Err(Refusal::Raised(m)) => return Err(m),
    }

    let data_dir = data_dir(env);
    let (atl_status, warn) = atl_apply(root, data_dir.as_deref(), env, deps);
    warnings.extend(warn);
    let guard = match guardrails_root(root, env) {
        Some(g) => (deps.ensure_guard_binary)(&g, GUARD_BUDGET, env),
        None => GuardBinaryStatus::Skipped("guardrails not found"),
    };
    let guard_value = obj(vec![("status", s(&guard.status_text()))]);

    // Check 2 of 3: the downloads can take a while. Re-read settings.json and recompute from
    // what is on disk, so an edit made meanwhile is either kept (we refuse) or never
    // overwritten.
    let stale = |warnings: &[String]| {
        obj(vec![
            ("ok", Value::Bool(false)),
            ("atl", obj(vec![("status", s(&atl_status))])),
            ("warnings", strs(warnings)),
            ("error", s(CHANGED_DURING_SETUP)),
            ("guard_binary", guard_value.clone()),
        ])
    };
    if sha256(&read_settings(&path)?) != expect {
        return Ok(stale(&warnings));
    }
    let plan = match settings_plan(root, env, remove_model) {
        Ok(p) => p,
        Err(Refusal::Caught(m)) => return Ok(refused(&m)),
        Err(Refusal::Raised(m)) => return Err(m),
    };
    let model_removed = remove_model
        && !settings::plan(&plan.text, &[settings::subagent_model_op()])
            .map_err(raise_text)?
            .is_empty();
    let before = state::read(env);
    let was_created = before.get("settings_created").is_some_and(truthy);
    let created = was_created || !lexists(&plan.path);
    let changed = plan.new_text != plan.text;
    // Record what we are about to do before doing it, so remove can always undo it.
    (deps.state_write)(
        env,
        vec![
            ("settings_ops".into(), Value::Array(plan.stored.clone())),
            ("settings_created".into(), Value::Bool(created)),
        ],
    )
    .map_err(raised)?;
    if changed {
        // Check 3 of 3: right before the write.
        if sha256(&read_settings(&path)?) != expect {
            let previous = before
                .get("settings_ops")
                .filter(|v| truthy(v))
                .cloned()
                .unwrap_or(Value::Array(Vec::new()));
            (deps.state_write)(
                env,
                vec![
                    ("settings_ops".into(), previous),
                    ("settings_created".into(), Value::Bool(was_created)),
                ],
            )
            .map_err(raised)?;
            return Ok(stale(&warnings));
        }
        (deps.settings_write)(&plan.path, &plan.new_text).map_err(raised)?;
    }
    // Only now, with settings.json written (a failed write returned above and touched nothing
    // else), delete what a pre-rename install left. The preview showed it.
    let legacy = clean_legacy(env, &mut warnings);

    let info = if skip_approve {
        None
    } else {
        repo_info(&cwd, env, deps)
    };
    let personal = personal_dir(env);
    let fresh = !personal.is_dir();
    fs::create_dir_all(&personal).map_err(|e| os_err(e, &personal))?;
    if fresh {
        fs::set_permissions(&personal, fs::Permissions::from_mode(0o700))
            .map_err(|e| os_err(e, &personal))?;
    }
    let (mut approved_key, mut approve_error) = (Value::Null, Value::Null);
    let (mut migrated, mut blocked) = (Value::Null, Value::Array(Vec::new()));
    let mut auto_memory = Value::Null;
    if let Some((repo_root, key)) = info {
        approved_key = Value::Str(key);
        match (deps.memory.approve)(&repo_root, env) {
            Ok(k) => approved_key = Value::Str(k),
            // The approval is already recorded.
            Err(PyExc::Other("UnsafeTarget", msg)) => {
                warnings.push(format!("repo memory is approved, but: {msg}"));
                approve_error = Value::Str(msg);
            }
            Err(e) => return Err(raised(e)),
        }
        // Claude Code's own auto memory is switched off only where the repo's memory works.
        auto_memory = if approve_error.is_null() {
            apply_repo_settings(&repo_root, env, deps)?
        } else {
            repo_settings_skipped(
                &repo_root,
                "repo memory could not be set up (see approve_error), so Claude Code's auto \
                 memory stays on",
            )
        };
        (migrated, blocked) = if move_notes {
            move_old_notes(&repo_root, env, &personal, deps)?
        } else {
            migrate_legacy(&repo_root, env, &personal, promote, deps)?
        };
    }
    let memory = obj(vec![
        ("approved_key", approved_key),
        ("approve_error", approve_error),
        ("auto_memory", auto_memory),
        ("migrated", migrated),
        ("blocked", blocked),
        (
            "originals",
            if move_notes {
                s(ORIGINALS_KEPT)
            } else {
                Value::Null
            },
        ),
        ("personal_dir", s(&pstr(&personal))),
    ]);

    // The op set this run applied: session start compares it with the current release's.
    let mut done = vec![
        ("setup_done".to_string(), s(&plugin_version(root))),
        ("settings_ops_version".to_string(), s(&plan.ops_version)),
    ];
    if let Some(d) = &data_dir {
        done.push(("data_dir".into(), s(d)));
    }
    (deps.state_write)(env, done).map_err(raised)?;
    Ok(obj(vec![
        ("ok", Value::Bool(true)),
        (
            "settings",
            obj(vec![
                ("path", s(&pstr(&plan.path))),
                ("changed", Value::Bool(changed)),
                ("diff", Value::Str(plan.diff)),
            ]),
        ),
        ("atl", obj(vec![("status", s(&atl_status))])),
        ("legacy_rtk", legacy),
        (
            "subagent_model",
            obj(vec![("removed", Value::Bool(model_removed))]),
        ),
        ("memory", memory),
        ("warnings", strs(&warnings)),
        ("guard_binary", guard_value),
    ]))
}

/// `_atl_target(env)`: `(real path to delete or None, status, warning or None)` for the
/// folder `name` under the plugin data folder (the downloaded binary; `label` names it in the
/// warnings). Only `realpath(data_dir)/<name>` is ever deleted, and only when data_dir sits
/// under `<config>/plugins/data/` and the folder is not a symlink.
fn data_folder_target(
    env: &Env,
    name: &str,
    label: &str,
) -> (Option<String>, &'static str, Option<String>) {
    let Some(d) = data_dir(env) else {
        return (None, "no plugin data folder recorded", None);
    };
    let folder = Path::new(&d).join(name);
    if !lexists(&folder) {
        return (None, "nothing to delete", None);
    }
    if is_symlink(&folder) {
        return (
            None,
            "left in place",
            Some(format!("the {label} folder is a symlink; left in place")),
        );
    }
    let text = |p: PathBuf| p.to_string_lossy().into_owned();
    let data_real = text(pypath::realpath(Path::new(&d)));
    let data_root = pypath::join(
        &pypath::join(&text(pypath::realpath(&paths::config_dir(env))), "plugins"),
        "data",
    );
    let real = text(pypath::realpath(Path::new(&pstr(&folder))));
    if !data_real.starts_with(&format!("{data_root}/")) || real != pypath::join(&data_real, name) {
        return (
            None,
            "left in place",
            Some(format!(
                "the {label} folder is not under the plugin data folder; left in place"
            )),
        );
    }
    (Some(real), "delete", None)
}

/// The downloaded ATL folder, `<data>/atl`.
fn atl_target(env: &Env) -> (Option<String>, &'static str, Option<String>) {
    data_folder_target(env, "atl", "atl")
}

/// The legacy folder a pre-rename install downloaded, `<data>/rtk`: same guards as [`atl_target`].
fn legacy_rtk_target(env: &Env) -> (Option<String>, &'static str, Option<String>) {
    data_folder_target(env, LEGACY_RTK_DIR, "legacy rtk")
}

/// `shutil.rmtree(path, onerror=_ignore_vanished)`: a file that disappears mid-delete (a
/// SQLite -wal/-shm) is fine. std's `remove_dir_all` already skips entries that vanish under
/// it; this also accepts the folder itself being gone.
fn rmtree_ignoring_vanished(path: &Path) -> Result<(), String> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(os_err(e, path)),
        _ => Ok(()),
    }
}

/// `_atl_history_target()`: `(path to delete or None, status, warning or None)` for a data
/// folder (`label` names it in the warning, as in "the atl history folder"). Deleted only when
/// it is a real folder, not a symlink.
fn history_target(path: PathBuf, label: &str) -> (Option<PathBuf>, &'static str, Option<String>) {
    if !lexists(&path) {
        return (None, "nothing to delete", None);
    }
    if is_symlink(&path) || !path.is_dir() {
        let warn = format!(
            "the {label} folder {} is not a plain folder; left in place",
            pstr(&path)
        );
        return (None, "left in place", Some(warn));
    }
    (Some(path), "delete", None)
}

/// ATL's history folder, [`state::atl_data_dir`].
fn atl_history_target(env: &Env) -> (Option<PathBuf>, &'static str, Option<String>) {
    history_target(state::atl_data_dir(env), "atl history")
}

/// The helper's data folder, `<ah>/helper`.
fn helper_data_dir(env: &Env) -> PathBuf {
    paths::anthology_home(env).join("helper")
}

fn helper_data_target(env: &Env) -> (Option<PathBuf>, &'static str, Option<String>) {
    history_target(helper_data_dir(env), "helper data")
}

/// The history folder of a pre-rename install, [`state::legacy_rtk_data_dir`].
fn legacy_rtk_history_target(env: &Env) -> (Option<PathBuf>, &'static str, Option<String>) {
    history_target(state::legacy_rtk_data_dir(env), "legacy rtk history")
}

/// A pre-rename install's `state.json` key, dropped by apply. `true` when it was there.
fn drop_legacy_state_key(env: &Env) -> Result<bool, String> {
    state::remove_keys(env, &[LEGACY_RTK_STATE_KEY]).map_err(raised)
}

/// What setup apply deletes of a pre-rename install, after settings.json is written and in this
/// order: the `state.json` key, the legacy `<data>/rtk`, the history folder. Each step is a warning when it
/// fails (settings.json is already written, so a retry finds what is left); a failed first step
/// stops the others, because a hook in another session that still has the key could recreate the
/// history while it is deleted. Returns `{state, dir, history}`, the status of each.
fn clean_legacy(env: &Env, warnings: &mut Vec<String>) -> Value {
    let (dir_real, mut dir_status, dir_warn) = legacy_rtk_target(env);
    let (history_real, mut history_status, history_warn) = legacy_rtk_history_target(env);
    warnings.extend(dir_warn);
    warnings.extend(history_warn);
    let state_status = match drop_legacy_state_key(env) {
        Ok(true) => "dropped",
        Ok(false) => "nothing to drop",
        Err(e) => {
            warnings.push(format!(
                "the legacy rtk entry in state.json could not be dropped, so the legacy rtk folders \
                 were left in place: {e}"
            ));
            return obj(vec![
                ("state", s("failed")),
                ("dir", s("left in place")),
                ("history", s("left in place")),
            ]);
        }
    };
    if let Some(real) = dir_real {
        match rmtree_ignoring_vanished(Path::new(&real)) {
            Ok(()) => dir_status = "deleted",
            Err(e) => {
                dir_status = "failed";
                warnings.push(format!("the legacy rtk folder could not be deleted: {e}"));
            }
        }
    }
    if let Some(history) = history_real {
        match rmtree_ignoring_vanished(&history) {
            Ok(()) => history_status = "deleted",
            Err(e) => {
                history_status = "failed";
                warnings.push(format!(
                    "the legacy rtk history folder could not be deleted: {e}"
                ));
            }
        }
    }
    obj(vec![
        ("state", s(state_status)),
        ("dir", s(dir_status)),
        ("history", s(history_status)),
    ])
}

/// The preview of [`clean_legacy`]: what apply would delete.
fn legacy_preview(env: &Env) -> Value {
    let (dir_real, dir_status, dir_warn) = legacy_rtk_target(env);
    let (_, history_status, history_warn) = legacy_rtk_history_target(env);
    let item = |dir: Value, status: &str, note: Option<String>| {
        let mut m = vec![("dir", dir), ("status", s(status))];
        if let Some(n) = note {
            m.push(("note", Value::Str(n)));
        }
        obj(m)
    };
    obj(vec![
        (
            "state",
            obj(vec![
                ("path", s(&pstr(&state::path(env)))),
                ("key", s(LEGACY_RTK_STATE_KEY)),
                (
                    "present",
                    Value::Bool(state::read(env).get(LEGACY_RTK_STATE_KEY).is_some()),
                ),
            ]),
        ),
        ("dir", item(opt_str(dir_real), dir_status, dir_warn)),
        (
            "history",
            item(
                s(&pstr(&state::legacy_rtk_data_dir(env))),
                history_status,
                history_warn,
            ),
        ),
    ])
}

/// Whether `installed_plugins.json` has an `anthology-guardrails@*` entry; a file that exists
/// but cannot be read, or has no `plugins` object, counts as one (keep the binary).
fn guardrails_installed(env: &Env) -> bool {
    let p = compat::config_dir(env)
        .join("plugins")
        .join("installed_plugins.json");
    if !lexists(&p) {
        return false;
    }
    let Some(data) = compat::read_json(&p) else {
        return true;
    };
    data.as_object()
        .and_then(|m| m.get("plugins"))
        .and_then(Value::as_object)
        .is_none_or(|plugins| {
            plugins
                .iter()
                .any(|(k, _)| k.starts_with(GUARDRAILS_PREFIX))
        })
}

/// `<ah>/bin` (D§8.8): `(folder to delete or None, status)`.
fn bin_target(env: &Env) -> (Option<PathBuf>, &'static str) {
    let bin = paths::anthology_home(env).join("bin");
    if !lexists(&bin) {
        return (None, "nothing to delete");
    }
    if guardrails_installed(env) {
        return (None, BIN_KEPT);
    }
    (Some(bin), "delete")
}

/// `remove(plugin_root, cwd, unapprove, unapprove_all, env, preview)`: undo setup. With
/// `preview` nothing is written: it reports the settings diff, the atl folder, `<ah>/bin` and
/// state.json that would be deleted, and what each approval flag would drop.
pub fn remove(
    plugin_root: &Path,
    cwd: Option<&Path>,
    unapprove: bool,
    unapprove_all: bool,
    env: &Env,
    preview: bool,
    deps: &SetupDeps,
) -> Value {
    let _ = plugin_root; // Python takes it and never reads it.
    result_or_error(try_remove(
        cwd,
        unapprove,
        unapprove_all,
        env,
        preview,
        deps,
    ))
}

fn try_remove(
    cwd: Option<&Path>,
    unapprove: bool,
    unapprove_all: bool,
    env: &Env,
    preview: bool,
    deps: &SetupDeps<'_>,
) -> Result<Value, String> {
    if unsupported(deps) {
        return Ok(obj(vec![
            ("ok", Value::Bool(false)),
            ("unsupported", Value::Bool(true)),
            ("error", s(REFUSAL)),
        ]));
    }
    let cwd = effective_cwd(cwd)?;
    // `_remove_plan(env)`.
    let st = state::read(env);
    let path = settings::settings_path(env);
    let text = read_settings(&path)?;
    let (mut new_text, mut diff) = (text.clone(), String::new());
    if st.get("settings_ops").is_some_and(truthy) {
        // Python's `revert` returns on a blank file and parses the text before `list(ops)`, so
        // a malformed `settings_ops` matters only for a settings file that parses.
        let reverted = if settings::is_blank(&text) {
            Ok((text.clone(), String::new()))
        } else {
            settings::revert_with_diff(&text, &[]).and_then(|_| {
                settings::stored_ops(st.get("settings_ops"))
                    .and_then(|ops| settings::revert_with_diff(&text, &ops))
            })
        };
        match reverted.map_err(classify) {
            Ok((n, d)) => (new_text, diff) = (n, d),
            Err(Refusal::Caught(m)) => {
                return Ok(refused(&format!(
                    "{m}; left untouched. Fix the file and run remove again."
                )));
            }
            Err(Refusal::Raised(m)) => return Err(m),
        }
    }
    let (atl_real, mut atl_status, atl_warn) = atl_target(env);
    let (history_real, mut history_status, history_warn) = atl_history_target(env);
    let (helper_real, mut helper_status, helper_warn) = helper_data_target(env);
    let (old_real, mut old_status, old_warn) = legacy_rtk_target(env);
    let (old_history_real, mut old_history_status, old_history_warn) =
        legacy_rtk_history_target(env);

    let changed = new_text != text;
    let repo_reverts = repo_settings_reverts(env);
    let repo_warnings = repo_reverts.iter().filter_map(|r| {
        r.note
            .as_ref()
            .filter(|n| n.starts_with("left in place"))
            .map(|n| format!("{}: {n}", pstr(&r.path)))
    });
    let warnings: Vec<String> = atl_warn
        .into_iter()
        .chain(history_warn)
        .chain(helper_warn)
        .chain(old_warn)
        .chain(old_history_warn)
        .chain(repo_warnings)
        .collect();
    let approved: Vec<String> = {
        let mut keys: Vec<String> = match memory_approve::load_approved(env).get("repos") {
            Some(Value::Object(repos)) => repos.iter().map(|(k, _)| k.to_string()).collect(),
            _ => Vec::new(),
        };
        keys.sort();
        keys
    };
    let this_repo = repo_info(&cwd, env, deps)
        .map(|(_, key)| key)
        .filter(|key| approved.contains(key));
    let (bin, mut bin_status) = bin_target(env);
    let settings_value = obj(vec![
        ("path", s(&pstr(&path))),
        ("changed", Value::Bool(changed)),
        ("diff", s(&diff)),
    ]);

    if preview {
        let state_path = state::path(env);
        return Ok(obj(vec![
            ("ok", Value::Bool(true)),
            ("preview", Value::Bool(true)),
            ("settings", settings_value),
            (
                "atl",
                obj(vec![("dir", opt_str(atl_real)), ("status", s(atl_status))]),
            ),
            (
                "atl_history",
                obj(vec![
                    ("dir", s(&pstr(&state::atl_data_dir(env)))),
                    ("status", s(history_status)),
                ]),
            ),
            (
                "helper_data",
                obj(vec![
                    ("dir", s(&pstr(&helper_data_dir(env)))),
                    ("status", s(helper_status)),
                ]),
            ),
            (
                "legacy_rtk",
                obj(vec![("dir", opt_str(old_real)), ("status", s(old_status))]),
            ),
            (
                "legacy_rtk_history",
                obj(vec![
                    ("dir", s(&pstr(&state::legacy_rtk_data_dir(env)))),
                    ("status", s(old_history_status)),
                ]),
            ),
            (
                "state",
                obj(vec![
                    ("path", s(&pstr(&state_path))),
                    ("exists", Value::Bool(state_path.exists())),
                ]),
            ),
            (
                "memory",
                obj(vec![
                    ("notes", s(NOTES_KEPT)),
                    ("repo_settings", repo_reverts_value(&repo_reverts)),
                    ("this_repo_approved", opt_str(this_repo.clone())),
                    (
                        "approved_total",
                        Value::Int(json::Int::Small(
                            i64::try_from(approved.len()).unwrap_or(i64::MAX),
                        )),
                    ),
                    (
                        "unapprove",
                        // `[this_repo] if this_repo else []`: an empty key is falsy
                        strs(
                            &this_repo
                                .iter()
                                .filter(|k| !k.is_empty())
                                .cloned()
                                .collect::<Vec<_>>(),
                        ),
                    ),
                    ("unapprove_all", strs(&approved)),
                ]),
            ),
            ("warnings", strs(&warnings)),
            (
                "guard_binary",
                obj(vec![
                    ("dir", opt_str(bin.map(|b| pstr(&b)))),
                    ("status", s(bin_status)),
                ]),
            ),
        ]));
    }

    if changed {
        if new_text.is_empty() && st.get("settings_created").is_some_and(truthy) {
            fs::remove_file(&path).map_err(|e| os_err(e, &path))?;
        } else {
            (deps.settings_write)(&path, &new_text).map_err(raised)?;
        }
    }
    for r in repo_reverts.iter().filter(|r| r.changed) {
        if r.delete {
            fs::remove_file(&r.path).map_err(|e| os_err(e, &r.path))?;
        } else {
            (deps.settings_write)(&r.path, &r.new_text).map_err(raised)?;
        }
    }
    // state.json goes first: without its atl_path (or the legacy rtk_path), the hook exits before
    // running the tool, so no hook in another session recreates the history while it is being
    // deleted.
    let state_path = state::path(env);
    match fs::remove_file(&state_path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(os_err(e, &state_path)),
        _ => {}
    }
    if let Some(real) = atl_real {
        rmtree_ignoring_vanished(Path::new(&real))?;
        atl_status = "deleted";
    }
    if let Some(history) = history_real {
        rmtree_ignoring_vanished(&history)?;
        history_status = "deleted";
    }
    if let Some(helper) = helper_real {
        rmtree_ignoring_vanished(&helper)?;
        helper_status = "deleted";
    }
    if let Some(real) = old_real {
        rmtree_ignoring_vanished(Path::new(&real))?;
        old_status = "deleted";
    }
    if let Some(history) = old_history_real {
        rmtree_ignoring_vanished(&history)?;
        old_history_status = "deleted";
    }
    if let Some(bin) = bin {
        // A symlinked `<ah>/bin` loses only the link, never what it points to.
        let removed = match fs::symlink_metadata(&bin) {
            Ok(m) if m.is_dir() => fs::remove_dir_all(&bin),
            _ => fs::remove_file(&bin),
        };
        removed.map_err(|e| os_err(e, &bin))?;
        bin_status = "deleted";
    }
    let mut unapproved = Vec::new();
    if unapprove_all {
        for key in &approved {
            if memory_approve::unapprove(key, env).map_err(raised)? {
                unapproved.push(key.clone());
            }
        }
    } else if unapprove
        && let Some(key) = this_repo.filter(|k| !k.is_empty())
        && memory_approve::unapprove(&key, env).map_err(raised)?
    {
        unapproved.push(key);
    }
    Ok(obj(vec![
        ("ok", Value::Bool(true)),
        ("settings", settings_value),
        ("atl", obj(vec![("status", s(atl_status))])),
        ("atl_history", obj(vec![("status", s(history_status))])),
        ("helper_data", obj(vec![("status", s(helper_status))])),
        ("legacy_rtk", obj(vec![("status", s(old_status))])),
        (
            "legacy_rtk_history",
            obj(vec![("status", s(old_history_status))]),
        ),
        (
            "memory",
            obj(vec![
                ("unapproved", strs(&unapproved)),
                ("notes", s(NOTES_KEPT)),
                ("repo_settings", repo_reverts_value(&repo_reverts)),
            ]),
        ),
        ("warnings", strs(&warnings)),
        ("guard_binary", obj(vec![("status", s(bin_status))])),
    ]))
}

// --- main -----------------------------------------------------------------------------------

/// Python's `ArgumentParser` (its prog is `anthology setup`; Python's was the script name).
fn parser() -> Spec {
    let common = |spec: Spec| {
        spec.arg(Arg::option(&["--plugin-root"]).required())
            .arg(Arg::option(&["--cwd"]))
            .arg(
                Arg::option(&["--json"])
                    .store_true()
                    .help("accepted for clarity; output is always JSON"),
            )
    };
    let apply = common(Spec::command())
        .arg(Arg::option(&["--expect-sha256"]).required())
        .arg(Arg::option(&["--skip-approve"]).store_true())
        .arg(
            Arg::option(&["--promote"])
                .append()
                .default(argparse::Value::List(Vec::new()))
                .metavar("FILE")
                .help("move this legacy note into the repo's memory (repeatable)"),
        )
        .arg(
            Arg::option(&["--remove-subagent-model"])
                .store_true()
                .help("also remove env.CLAUDE_CODE_SUBAGENT_MODEL from settings.json"),
        )
        .arg(Arg::option(&["--move-old-notes"]).store_true().help(
            "move the notes Claude Code's auto memory saved for this repo by type: \
                 project, feedback and reference notes into the repo's memory, user notes \
                 into personal memory",
        ))
        .arg(
            Arg::option(&["--rules"])
                .append()
                .default(argparse::Value::List(Vec::new()))
                .metavar("PATH")
                .help(
                    "set `rules` in the repo's .claude/anthology.json to these repo-relative \
                     files (repeatable)",
                ),
        )
        .arg(
            Arg::option(&["--agents"])
                .choices(&["anthology", "project"])
                .help("set `agents` in the repo's .claude/anthology.json"),
        );
    let remove = common(Spec::command())
        .arg(Arg::option(&["--unapprove"]).store_true())
        .arg(Arg::option(&["--unapprove-all"]).store_true())
        .arg(
            Arg::option(&["--preview"])
                .store_true()
                .help("write nothing; show what remove would change"),
        );
    let preflight = common(Spec::command())
        .arg(
            Arg::option(&["--line"])
                .required()
                .metavar("LINE")
                .help("the command line to classify"),
        )
        .arg(
            Arg::option(&["--mode"])
                .choices(&["default", "auto", "bypass"])
                .default(argparse::Value::Str("default".into()))
                .help("the permission mode the line will run in"),
        )
        .arg(
            Arg::option(&["--record"])
                .store_true()
                .help("record a cacheable approval in state.json (bounded)"),
        );
    let approve = common(Spec::command());
    Spec::new("anthology setup")
        .description("/anthology:setup: preview, apply, remove, preflight and approve")
        .subcommands(
            Subcommands::new()
                .dest("command")
                .required()
                .parser("preview", None, common(Spec::command()))
                .parser("apply", None, apply)
                .parser("remove", None, remove)
                .parser(
                    "preflight",
                    Some("classify a command and consult the bounded approval cache"),
                    preflight,
                )
                .parser(
                    "approve",
                    Some("approve the current repo for Anthology memory in one step"),
                    approve,
                ),
        )
}

/// `main`'s exit code for a result: 2 unsupported, 1 when `ok` is false, else 0 (GC-5).
fn exit_code(result: &Value) -> i32 {
    let m = result.as_object();
    let get = |k: &str| m.and_then(|m| m.get(k));
    if matches!(get("supported"), Some(Value::Bool(false)))
        || get("unsupported").is_some_and(truthy)
    {
        return 2;
    }
    match get("ok") {
        Some(ok) if !truthy(ok) => 1,
        _ => 0,
    }
}

/// Python `main(argv)`: returns (exit code, stdout text exactly as Python prints it, stderr text).
pub fn main(argv: &[String], env: &Env, deps: &SetupDeps) -> (i32, String, String) {
    let args: Vec<OsString> = argv.iter().map(OsString::from).collect();
    let parsed = match argparse::parse(&parser(), &args) {
        Ok(p) => p,
        Err(u) => return (u.code, u.stdout, u.stderr),
    };
    let os = |dest: &str| parsed.os_str(dest).map(PathBuf::from);
    let root = os("plugin_root").unwrap_or_default();
    let cwd = os("cwd");
    let result = match parsed.str("command") {
        Some("preview") => preview(&root, cwd.as_deref(), env, deps),
        Some("apply") => {
            let expect = parsed
                .os_str("expect_sha256")
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_default();
            let promote: Vec<String> = parsed
                .list("promote")
                .iter()
                .filter_map(|v| v.as_os_str().map(|o| o.to_string_lossy().into_owned()))
                .collect();
            let raw_rules: Vec<OsString> = parsed
                .list("rules")
                .iter()
                .filter_map(|v| v.as_os_str().map(OsString::from))
                .collect();
            let agents = parsed.str("agents");
            let writes_config = !raw_rules.is_empty() || agents.is_some();
            let refusal = if writes_config && parsed.flag("skip_approve") {
                Some(
                    "--rules and --agents write the repo's .claude/anthology.json, which counts \
                     only in an approved repo; they cannot be combined with --skip-approve"
                        .to_string(),
                )
            } else {
                rules_problem(cwd.as_deref(), &raw_rules, env, deps)
            };
            if let Some(why) = refusal {
                let u = argparse::error(&parser(), &why);
                return (u.code, u.stdout, u.stderr);
            }
            let rules: Vec<String> = raw_rules
                .iter()
                .filter_map(|o| o.to_str().map(str::to_string))
                .collect();
            let mut applied = apply_full(
                &root,
                &expect,
                cwd.as_deref(),
                parsed.flag("skip_approve"),
                env,
                &promote,
                parsed.flag("remove_subagent_model"),
                parsed.flag("move_old_notes"),
                deps,
            );
            if writes_config
                && exit_code(&applied) == 0
                && let Value::Object(fields) = &mut applied
            {
                let written = apply_project_rules(cwd.as_deref(), &rules, agents, env, deps);
                fields.insert("project_rules".into(), written);
            }
            applied
        }
        Some("preflight") => preflight(
            env,
            deps,
            &parsed.str("line").map(str::to_string).unwrap_or_default(),
            parsed.str("mode").unwrap_or("default"),
            parsed.flag("record"),
        )
        .unwrap_or_else(|e| refused(&raised(e))),
        Some("approve") => {
            approve_repo(cwd.as_deref(), env, deps).unwrap_or_else(|e| refused(&raised(e)))
        }
        _ => remove(
            &root,
            cwd.as_deref(),
            parsed.flag("unapprove"),
            parsed.flag("unapprove_all"),
            env,
            parsed.flag("preview"),
            deps,
        ),
    };
    let out = json::dumps(&result, &json::INDENT2) + "\n";
    (exit_code(&result), out, String::new())
}
