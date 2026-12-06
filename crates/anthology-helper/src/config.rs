//! The helper's config: roles, connections and limits, in `<ah>/helper/config.json`.
//!
//! The folder is mode 700 and the file mode 600. The file holds no secret: it names the key file
//! and the variable in it, never the value. Provider ids are data: they live in the connections
//! the user adds, never in this source.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anthology_core::{Env, fsx, paths};
use anthology_pycompat::json::{self, Int, Map, Value};

use crate::pairing::{self, Endpoint};

/// Seconds without output before a worker counts as stalled.
pub const DEFAULT_STALL_SECS: u64 = 300;
/// Seconds a worker may take to start.
pub const DEFAULT_START_SECS: u64 = 120;
/// The most text a `read` job may be given: 400 KB.
pub const DEFAULT_READ_LIMIT: u64 = 409_600;
/// Changed lines above which the command asks for a final check.
pub const DEFAULT_REVIEW_LINES: u32 = 200;

/// The config file's own version.
const VERSION: i64 = 1;
/// The most bytes read from the config file.
const MAX_CONFIG_BYTES: u64 = 1 << 20;

/// What a role is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Default,
    Fallback,
    Bulk,
    Harder,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Default => "default",
            Role::Fallback => "fallback",
            Role::Bulk => "bulk",
            Role::Harder => "harder",
        }
    }

    pub fn parse(s: &str) -> Option<Role> {
        match s {
            "default" => Some(Role::Default),
            "fallback" => Some(Role::Fallback),
            "bulk" => Some(Role::Bulk),
            "harder" => Some(Role::Harder),
            _ => None,
        }
    }
}

/// How a job touches the files: `write` works in a worktree, `read` only reads a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    Write,
    Read,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Write => "write",
            Mode::Read => "read",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        match s {
            "write" => Some(Mode::Write),
            "read" => Some(Mode::Read),
            _ => None,
        }
    }
}

/// The program that runs a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EngineKind {
    ClaudeCode,
}

impl EngineKind {
    pub fn name(self) -> &'static str {
        match self {
            EngineKind::ClaudeCode => "claude-code",
        }
    }

    pub fn parse(s: &str) -> Option<EngineKind> {
        match s {
            "claude-code" => Some(EngineKind::ClaudeCode),
            _ => None,
        }
    }
}

/// What a role runs on: an endpoint, an engine and a bare model name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleSpec {
    pub endpoint: Endpoint,
    pub engine: EngineKind,
    pub model: String,
}

/// A Console provider id the user added (a bring-your-own-key account).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

/// What to do when the quota of a connection runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuotaBehavior {
    Wait,
    SonnetNow,
}

impl QuotaBehavior {
    pub fn name(self) -> &'static str {
        match self {
            QuotaBehavior::Wait => "wait",
            QuotaBehavior::SonnetNow => "sonnet",
        }
    }

    pub fn parse(s: &str) -> Option<QuotaBehavior> {
        match s {
            "wait" => Some(QuotaBehavior::Wait),
            "sonnet" => Some(QuotaBehavior::SonnetNow),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelperConfig {
    /// The key file's name inside `~/.config/anthology-helper/`.
    pub key_file: String,
    /// The variable in that file that holds the key.
    pub key_var: String,
    pub connections: Vec<Connection>,
    pub roles: BTreeMap<Role, RoleSpec>,
    pub quota: QuotaBehavior,
    pub stall_secs: u64,
    pub start_secs: u64,
    pub read_limit_bytes: u64,
    pub review_lines: u32,
}

/// `<ah>/helper`: the helper's state folder.
pub fn helper_dir(env: &Env) -> PathBuf {
    paths::anthology_home(env).join("helper")
}

/// `<ah>/helper/config.json`.
pub fn config_path(env: &Env) -> PathBuf {
    helper_dir(env).join("config.json")
}

/// The shipped defaults: `default` is Console Haiku, `fallback` is Console Sonnet, and `bulk` is
/// the Go model when the user has Go. `harder` has no default and there is no backup role.
pub fn defaults(
    key_file: &str,
    key_var: &str,
    connections: Vec<Connection>,
    go: bool,
) -> HelperConfig {
    let spec = |endpoint, model: &str| RoleSpec {
        endpoint,
        engine: EngineKind::ClaudeCode,
        model: model.to_string(),
    };
    let mut roles = BTreeMap::new();
    roles.insert(Role::Default, spec(Endpoint::Console, "claude-haiku-5-5"));
    roles.insert(Role::Fallback, spec(Endpoint::Console, "claude-sonnet-5-5"));
    if go {
        roles.insert(Role::Bulk, spec(Endpoint::Go, "glm-5.3-flash"));
    }
    HelperConfig {
        key_file: key_file.to_string(),
        key_var: key_var.to_string(),
        connections,
        roles,
        quota: QuotaBehavior::Wait,
        stall_secs: DEFAULT_STALL_SECS,
        start_secs: DEFAULT_START_SECS,
        read_limit_bytes: DEFAULT_READ_LIMIT,
        review_lines: DEFAULT_REVIEW_LINES,
    }
}

/// The model id a run sends: `<provider id>/<model>` on Console with a connection, else the bare
/// model.
pub fn model_id(spec: &RoleSpec, conn: Option<&Connection>) -> String {
    match (spec.endpoint, conn) {
        (Endpoint::Console, Some(c)) => format!("{}/{}", c.id, spec.model),
        _ => spec.model.clone(),
    }
}

/// What a provider id may be, in words: the rule of [`valid_provider_id`].
pub const PROVIDER_ID_RULE: &str =
    "1 to 64 letters, digits, '.', '_' or '-', starting with a letter or digit";

/// `[A-Za-z0-9][A-Za-z0-9._-]{0,63}`.
pub fn valid_provider_id(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && s.len() <= 64
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// `^[A-Za-z0-9._-]+\.env$`.
fn valid_key_file(s: &str) -> bool {
    s.strip_suffix(".env").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    })
}

/// `^[A-Z_][A-Z0-9_]*$`.
fn valid_key_var(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_uppercase() || c == '_')
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// What is wrong with the config, one line each; empty means valid. Every refusal of the pairing
/// rule is named with its role.
pub fn validate(cfg: &HelperConfig) -> Vec<String> {
    let mut problems = Vec::new();
    if !valid_key_file(&cfg.key_file) {
        problems.push(format!(
            "key_file {:?} must be letters, digits, '.', '_' or '-' and end in .env",
            cfg.key_file
        ));
    }
    if !valid_key_var(&cfg.key_var) {
        problems.push(format!(
            "key_var {:?} must be capital letters, digits and '_', and not start with a digit",
            cfg.key_var
        ));
    }
    let mut seen = BTreeSet::new();
    for c in &cfg.connections {
        if !valid_provider_id(&c.id) {
            problems.push(format!(
                "connection id {:?} must be {PROVIDER_ID_RULE}",
                c.id
            ));
        }
        if !seen.insert(c.id.as_str()) {
            problems.push(format!("connection id {:?} is listed twice", c.id));
        }
        if c.label.chars().any(char::is_control) {
            problems.push(format!(
                "connection {:?}: the label has a control character",
                c.id
            ));
        }
    }
    for (role, spec) in &cfg.roles {
        if spec.model.contains('/') {
            problems.push(format!(
                "role {}: the model is a bare name without '/' ({:?}); the provider id comes from a connection",
                role.name(),
                spec.model
            ));
        }
        if let Err(e) = pairing::check_pair(spec.endpoint, &spec.model) {
            problems.push(format!("role {}: {e}", role.name()));
        }
    }
    let has_connection = cfg.connections.iter().any(|c| c.enabled);
    let has_go_role = cfg.roles.values().any(|r| r.endpoint == Endpoint::Go);
    if !has_connection {
        let console: Vec<&str> = cfg
            .roles
            .iter()
            .filter(|(_, r)| r.endpoint == Endpoint::Console)
            .map(|(role, _)| role.name())
            .collect();
        if !console.is_empty() {
            problems.push(format!(
                "console roles ({}) need an enabled connection",
                console.join(", ")
            ));
        } else if !has_go_role {
            problems.push(
                "no enabled connection and no go role: the helper has nothing to run on"
                    .to_string(),
            );
        }
    }
    problems
}

fn int(n: u64) -> Value {
    Value::Int(Int::Small(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

/// The config as the file holds it: the version, the key file and variable, the connections, the
/// roles, the quota behavior and the limits.
pub fn to_json(cfg: &HelperConfig) -> String {
    let mut root = Map::new();
    root.insert("version".to_string(), Value::Int(Int::Small(VERSION)));
    root.insert("key_file".to_string(), text(&cfg.key_file));
    root.insert("key_var".to_string(), text(&cfg.key_var));
    let connections = cfg
        .connections
        .iter()
        .map(|c| {
            let mut m = Map::new();
            m.insert("id".to_string(), text(&c.id));
            m.insert("label".to_string(), text(&c.label));
            m.insert("enabled".to_string(), Value::Bool(c.enabled));
            Value::Object(m)
        })
        .collect();
    root.insert("connections".to_string(), Value::Array(connections));
    let mut roles = Map::new();
    for (role, spec) in &cfg.roles {
        let mut m = Map::new();
        m.insert("endpoint".to_string(), text(spec.endpoint.name()));
        m.insert("engine".to_string(), text(spec.engine.name()));
        m.insert("model".to_string(), text(&spec.model));
        roles.insert(role.name().to_string(), Value::Object(m));
    }
    root.insert("roles".to_string(), Value::Object(roles));
    root.insert("quota".to_string(), text(cfg.quota.name()));
    root.insert("stall_secs".to_string(), int(cfg.stall_secs));
    root.insert("start_secs".to_string(), int(cfg.start_secs));
    root.insert("read_limit_bytes".to_string(), int(cfg.read_limit_bytes));
    root.insert("review_lines".to_string(), int(u64::from(cfg.review_lines)));
    let mut out = json::dumps(&Value::Object(root), &json::INDENT2);
    out.push('\n');
    out
}

fn req_str<'a>(m: &'a Map, key: &str, ctx: &str) -> Result<&'a str, String> {
    m.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("{ctx}: \"{key}\" must be a string"))
}

fn req_name<T>(
    m: &Map,
    key: &str,
    ctx: &str,
    parse: impl Fn(&str) -> Option<T>,
) -> Result<T, String> {
    let s = req_str(m, key, ctx)?;
    parse(s).ok_or_else(|| format!("{ctx}: unknown {key} {s:?}"))
}

/// A whole number that is absent (`default`) or not negative.
fn opt_num(m: &Map, key: &str, default: u64) -> Result<u64, String> {
    match m.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_i64()
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| format!("\"{key}\" must be a whole number, 0 or more")),
    }
}

fn parse(doc: &str) -> Result<HelperConfig, String> {
    let v = json::loads(doc).map_err(|e| e.py_str(doc))?;
    let root = v.as_object().ok_or("not a JSON object")?;
    if root.get("version").and_then(Value::as_i64) != Some(VERSION) {
        return Err(format!("\"version\" must be {VERSION}"));
    }
    let key_file = req_str(root, "key_file", "config")?.to_string();
    let key_var = req_str(root, "key_var", "config")?.to_string();

    let mut connections = Vec::new();
    let items = root
        .get("connections")
        .and_then(Value::as_array)
        .ok_or("\"connections\" must be an array")?;
    for (i, item) in items.iter().enumerate() {
        let ctx = format!("connection {i}");
        let m = item
            .as_object()
            .ok_or_else(|| format!("{ctx}: not an object"))?;
        connections.push(Connection {
            id: req_str(m, "id", &ctx)?.to_string(),
            label: req_str(m, "label", &ctx)?.to_string(),
            enabled: m
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| format!("{ctx}: \"enabled\" must be true or false"))?,
        });
    }

    let mut roles = BTreeMap::new();
    let table = root
        .get("roles")
        .and_then(Value::as_object)
        .ok_or("\"roles\" must be an object")?;
    for (name, spec) in table.iter() {
        // An unknown role is refused, not dropped: the user's intent for it would go unseen.
        let Some(role) = Role::parse(name) else {
            return Err(format!("unknown role {name:?}"));
        };
        let ctx = format!("role {name}");
        let m = spec
            .as_object()
            .ok_or_else(|| format!("{ctx}: not an object"))?;
        roles.insert(
            role,
            RoleSpec {
                endpoint: req_name(m, "endpoint", &ctx, Endpoint::parse)?,
                engine: req_name(m, "engine", &ctx, EngineKind::parse)?,
                model: req_str(m, "model", &ctx)?.to_string(),
            },
        );
    }

    let quota = match root.get("quota") {
        None => QuotaBehavior::Wait,
        Some(_) => req_name(root, "quota", "config", QuotaBehavior::parse)?,
    };
    let review_lines = u32::try_from(opt_num(
        root,
        "review_lines",
        u64::from(DEFAULT_REVIEW_LINES),
    )?)
    .map_err(|_| "\"review_lines\" is too large".to_string())?;
    Ok(HelperConfig {
        key_file,
        key_var,
        connections,
        roles,
        quota,
        stall_secs: opt_num(root, "stall_secs", DEFAULT_STALL_SECS)?,
        start_secs: opt_num(root, "start_secs", DEFAULT_START_SECS)?,
        read_limit_bytes: opt_num(root, "read_limit_bytes", DEFAULT_READ_LIMIT)?,
        review_lines,
    })
}

/// The saved config; `None` when there is no file. A file that cannot be read or does not parse
/// is an error naming the file, never a silent default. The file must be a regular file: a link
/// is refused. Unknown keys are ignored.
pub fn load(env: &Env) -> Result<Option<HelperConfig>, String> {
    let path = config_path(env);
    match fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    }
    // One byte past the bound, so an oversized file is told from one that is exactly the bound.
    let bytes = fsx::read_regular(&path, Some(MAX_CONFIG_BYTES + 1))
        .map_err(|e| format!("cannot read {}: {}", path.display(), e.py_str()))?;
    if bytes.len() as u64 > MAX_CONFIG_BYTES {
        return Err(format!(
            "{} is larger than the {MAX_CONFIG_BYTES}-byte limit for the config file",
            path.display()
        ));
    }
    let doc =
        String::from_utf8(bytes).map_err(|_| format!("{} is not valid UTF-8", path.display()))?;
    parse(&doc)
        .map(Some)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// An exclusive lock on `<config>.lock`, the same file naming the store uses, held until the
/// guard drops. Every writer of `config.json` takes it around its load and save, so a change
/// made by one is not lost to another. `None` when the helper folder does not exist yet: there
/// is no config to change or lose, and the load or save that follows says so (or creates the
/// folder).
///
/// The lock file is opened as the stores' lock files are: a link is not followed, a named pipe
/// does not block the open, and anything but a regular file is refused.
pub fn lock(env: &Env) -> Result<Option<fs::File>, String> {
    let Some(file) = open_lock(env)? else {
        return Ok(None);
    };
    file.lock()
        .map_err(|e| format!("cannot lock the helper config: {e}"))?;
    Ok(Some(file))
}

/// Why [`lock_within`] gave no lock.
#[derive(Debug, PartialEq, Eq)]
pub enum LockError {
    /// Another process held the lock for the whole wait.
    Busy,
    /// The lock file could not be opened or locked; the text says why.
    Failed(String),
}

/// Like [`lock`], but waits at most `wait` for a holder to let go, so a caller that must not be
/// held up (the session-start hook) skips instead.
pub fn lock_within(env: &Env, wait: Duration) -> Result<Option<fs::File>, LockError> {
    let Some(file) = open_lock(env).map_err(LockError::Failed)? else {
        return Ok(None);
    };
    let deadline = Instant::now() + wait;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(file)),
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(fs::TryLockError::WouldBlock) => return Err(LockError::Busy),
            Err(fs::TryLockError::Error(e)) => {
                return Err(LockError::Failed(format!(
                    "cannot lock the helper config: {e}"
                )));
            }
        }
    }
}

/// `<config>.lock`, opened and created at mode 600; `None` when the helper folder is missing.
fn open_lock(env: &Env) -> Result<Option<fs::File>, String> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut name = config_path(env).into_os_string();
    name.push(".lock");
    let opened = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&name);
    match opened {
        Ok(file) if file.metadata().is_ok_and(|m| m.file_type().is_file()) => Ok(Some(file)),
        Ok(_) => Err("the helper config lock is not a regular file".to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot open the helper config lock: {e}")),
    }
}

/// Writes the config: the folder at mode 700 (narrowed again if it was wider), then the file at
/// mode 600 through a temp file and a rename. It does not validate: callers run [`validate`].
pub fn save(env: &Env, cfg: &HelperConfig) -> Result<(), String> {
    let dir = helper_dir(env);
    fsx::mkdir_parents(&dir)
        .map_err(|e| format!("cannot create {}: {}", dir.display(), e.py_str()))?;
    if !fsx::is_real_dir(&dir) {
        return Err(format!("{} is not a folder", dir.display()));
    }
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("cannot protect {}: {e}", dir.display()))?;
    let path = config_path(env);
    fsx::atomic_write(&path, to_json(cfg).as_bytes(), 0o600, ".tmp-", ".part")
        .map_err(|e| format!("cannot write {}: {}", path.display(), e.py_str()))
}
