//! `anthology helper setup preview|apply`: what the setup step shows, and the one write after the
//! user agrees. The logic is `anthology_helper::setup`; this file reads the command line, asks
//! `opencode` whether Go is there, and passes in the repo facts and the repo-switch write, which
//! need `anthology-runtime`.
//!
//! Every command prints one JSON object on stdout. `preview` exits 0 (its `errors` list says what
//! would block `apply`). `apply` exits 0 with `{"ok":true,…}`, or 1 with `{"ok":false,"errors":[…]}`;
//! a bad argument is the same refusal.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::{Env, git, paths};
use anthology_helper::config::{self, QuotaBehavior, Role};
use anthology_helper::pairing::Endpoint;
use anthology_helper::setup::{self, Repo, SetupArgs};
use anthology_pycompat::json::{self, Map, Value};
use anthology_runtime::{project, project_rules};

use crate::cmd::Output;

const USAGE: &str = "usage: anthology helper setup preview|apply [--cwd <dir>] [--key-file <name> --key-var <VAR>] [--connection <id>=<label>]... [--go] [--role <role>=<endpoint>:<model>]... [--quota wait|sonnet] [--check] [--repo-on]";

/// How long `opencode models` may take.
const DETECT_TIMEOUT: Duration = Duration::from_secs(15);
/// The most `opencode models` output read.
const DETECT_MAX_BYTES: u64 = 1 << 20;

pub fn run(args: &[OsString]) -> Output {
    let env = Env::from_process();
    run_with(args, &env, std::env::current_dir().ok(), &|| {
        opencode_lists_go(&env)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Preview,
    Apply,
}

fn reply(code: i32, doc: &Value) -> Output {
    let mut text = json::dumps(doc, &json::PY_DEFAULT_UNICODE);
    text.push('\n');
    Output {
        stdout: text.into_bytes(),
        code,
        ..Output::default()
    }
}

/// `{"ok":false,"errors":[message]}` and exit 1.
fn refusal(message: String) -> Output {
    let mut doc = Map::new();
    doc.insert("ok".to_string(), Value::Bool(false));
    doc.insert(
        "errors".to_string(),
        Value::Array(vec![Value::Str(message)]),
    );
    reply(1, &Value::Object(doc))
}

fn run_with(
    args: &[OsString],
    env: &Env,
    current_dir: Option<PathBuf>,
    detect: &dyn Fn() -> bool,
) -> Output {
    let (mode, mut parsed) = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => return refusal(message),
    };
    let cwd = match (&parsed.cwd.as_os_str().is_empty(), current_dir) {
        (false, Some(base)) => base.join(&parsed.cwd),
        (false, None) => parsed.cwd.clone(),
        (true, Some(base)) => base,
        (true, None) => return refusal("cannot tell the current folder; pass --cwd".to_string()),
    };
    parsed.cwd = cwd;
    let root = project::repo_dir(&parsed.cwd);
    let repo = Repo {
        approved: project::repo_approved(env, &parsed.cwd),
        helper: project::switch(&root, "helper") == Some(true),
        root,
    };
    match mode {
        Mode::Preview => reply(0, &setup::preview(env, &parsed, &repo, detect)),
        Mode::Apply => {
            // Apply loads the saved config, plans and saves it: one lock around all three, so a
            // `connections add` that runs at the same time is not overwritten.
            let _lock = match lock_config(env) {
                Ok(lock) => lock,
                Err(e) => return refusal(e),
            };
            let out = setup::apply(env, &parsed, &repo, &write_switch);
            let ok = out
                .as_object()
                .and_then(|o| o.get("ok"))
                .and_then(Value::as_bool)
                == Some(true);
            reply(if ok { 0 } else { 1 }, &out)
        }
    }
}

/// An exclusive lock on `<config>.lock`, held until the guard drops: the same file and method as
/// `connections.rs` (a copy; the lead merges the two). `None` when the helper folder does not
/// exist yet: there is no config to lose, and the save creates the folder.
fn lock_config(env: &Env) -> Result<Option<File>, String> {
    let mut name = config::config_path(env).into_os_string();
    name.push(".lock");
    let opened = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&name);
    match opened {
        Ok(file) => {
            file.lock()
                .map_err(|e| format!("cannot lock the helper config: {e}"))?;
            Ok(Some(file))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot open the helper config lock: {e}")),
    }
}

/// The repo switch: `"helper": true` in the repo's `.claude/anthology.json`.
fn write_switch(root: &Path) -> Result<bool, String> {
    project_rules::write_setting(root, "helper", Value::Bool(true))
}

/// The flag's value, once.
fn once(slot: &mut Option<String>, flag: &str, value: Option<&OsString>) -> Result<(), String> {
    let value = value
        .and_then(|v| v.to_str())
        .ok_or_else(|| format!("{flag} needs a value (UTF-8 text)"))?;
    if slot.replace(value.to_string()).is_some() {
        return Err(format!("{flag} was given twice"));
    }
    Ok(())
}

fn parse(args: &[OsString]) -> Result<(Mode, SetupArgs), String> {
    let mode = match args.first().and_then(|a| a.to_str()) {
        Some("preview") => Mode::Preview,
        Some("apply") => Mode::Apply,
        Some(other) => return Err(format!("unknown command: setup {other}\n{USAGE}")),
        None => return Err(USAGE.to_string()),
    };
    let mut parsed = SetupArgs::default();
    let mut cwd: Option<String> = None;
    let mut quota: Option<String> = None;
    let mut it = args[1..].iter();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--cwd") => once(&mut cwd, "--cwd", it.next())?,
            Some("--key-file") => once(&mut parsed.key_file, "--key-file", it.next())?,
            Some("--key-var") => once(&mut parsed.key_var, "--key-var", it.next())?,
            Some("--quota") => once(&mut quota, "--quota", it.next())?,
            Some("--connection") => {
                let value = it.next().and_then(|v| v.to_str());
                parsed.connections.push(connection(value)?);
            }
            Some("--role") => {
                let value = it.next().and_then(|v| v.to_str());
                parsed.roles.push(role(value)?);
            }
            Some("--go") => parsed.go = true,
            Some("--check") => parsed.check = true,
            Some("--repo-on") => parsed.repo_on = true,
            _ => {
                return Err(format!(
                    "unknown argument {:?}\n{USAGE}",
                    arg.to_string_lossy()
                ));
            }
        }
    }
    if let Some(cwd) = cwd {
        parsed.cwd = PathBuf::from(cwd);
    }
    if let Some(q) = quota {
        parsed.quota = Some(
            QuotaBehavior::parse(&q)
                .ok_or_else(|| format!("--quota must be wait or sonnet, not {q:?}"))?,
        );
    }
    Ok((mode, parsed))
}

/// `<id>=<label>`: the id up to the first `=`.
fn connection(value: Option<&str>) -> Result<(String, String), String> {
    let value = value.ok_or("--connection needs <id>=<label>")?;
    match value.split_once('=') {
        Some((id, label)) if !id.is_empty() && !label.is_empty() => {
            Ok((id.to_string(), label.to_string()))
        }
        _ => Err(format!("--connection needs <id>=<label>, not {value:?}")),
    }
}

/// `<role>=<endpoint>:<model>`: the model may hold `:` itself, the endpoint cannot.
fn role(value: Option<&str>) -> Result<(Role, Endpoint, String), String> {
    let value = value.ok_or("--role needs <role>=<endpoint>:<model>")?;
    let bad = || format!("--role needs <role>=<endpoint>:<model>, not {value:?}");
    let (name, rest) = value.split_once('=').ok_or_else(bad)?;
    let (endpoint, model) = rest.split_once(':').ok_or_else(bad)?;
    let role = Role::parse(name)
        .ok_or_else(|| format!("unknown role {name:?}: use default, fallback, bulk or harder"))?;
    let endpoint = Endpoint::parse(endpoint)
        .ok_or_else(|| format!("unknown endpoint {endpoint:?}: use console or go"))?;
    if model.is_empty() {
        return Err(bad());
    }
    Ok((role, endpoint, model.to_string()))
}

/// Whether `opencode models` lists a `opencode-go/` model. `false` when `opencode` is not on the
/// PATH (absolute entries only), does not answer within 15 seconds or fails. It runs in the home
/// folder, so no repo can steer it with a project config.
fn opencode_lists_go(env: &Env) -> bool {
    let Some(bin) = git::find_on_absolute_path("opencode", env.get_os("PATH")) else {
        return false;
    };
    let mut cmd = Command::new(bin);
    cmd.arg("models")
        .current_dir(paths::home(env))
        .env_clear()
        .envs(env.iter())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return false;
    };
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(DETECT_MAX_BYTES).read_to_end(&mut bytes);
        let _ = sender.send(bytes);
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if start.elapsed() < DETECT_TIMEOUT => {
                thread::sleep(Duration::from_millis(50));
            }
            _ => {
                // Failed or too slow: kill it and leave the reader thread to end on its own when
                // the pipe closes. A program that left a child holding the pipe open would block
                // a join forever, so nothing here joins it.
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
    // The output is already in the pipe; the wait only guards against a child that kept it open.
    let Ok(bytes) = receiver.recv_timeout(Duration::from_secs(2)) else {
        return false;
    };
    String::from_utf8_lossy(&bytes)
        .lines()
        .any(|l| l.trim_start().starts_with("opencode-go/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn call(args: &[&str], env: &Env, cwd: &Path, go: bool) -> (i32, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = run_with(&args, env, Some(cwd.to_path_buf()), &|| go);
        (out.code, String::from_utf8(out.stdout).expect("utf-8"))
    }

    fn home() -> (tempfile::TempDir, Env) {
        let dir = tempfile::tempdir().expect("tmp");
        let env = Env::default().with_os("HOME", dir.path());
        (dir, env)
    }

    #[test]
    fn a_bad_argument_is_a_refusal_with_exit_1() {
        let (dir, env) = home();
        for args in [
            &["preview", "--role", "bulk=go"][..],
            &["preview", "--role", "nobody=go:glm-5.3-flash"],
            &["preview", "--role", "bulk=moon:glm-5.3-flash"],
            &["preview", "--connection", "no-label"],
            &["preview", "--connection", "=x"],
            &["preview", "--quota", "later"],
            &["preview", "--cwd"],
            &["preview", "--key-file", "a.env", "--key-file", "b.env"],
            &["preview", "--surprise"],
            &["publish"],
            &[],
        ] {
            let (code, out) = call(args, &env, dir.path(), false);
            assert_eq!(code, 1, "{args:?}");
            assert!(
                out.starts_with("{\"ok\": false, \"errors\": ["),
                "{args:?}: {out}"
            );
        }
    }

    #[test]
    fn preview_with_nothing_found_offers_nothing() {
        let (dir, env) = home();
        let (code, out) = call(&["preview"], &env, dir.path(), false);
        assert_eq!(code, 0);
        let doc = json::loads(&out).expect("json");
        let doc = doc.as_object().expect("object");
        assert_eq!(doc.get("offer").and_then(Value::as_bool), Some(false));
        assert!(!anthology_helper::config::helper_dir(&env).exists());
    }

    #[test]
    fn go_seen_by_detect_is_an_offer() {
        let (dir, env) = home();
        let (code, out) = call(&["preview"], &env, dir.path(), true);
        assert_eq!(code, 0);
        assert!(out.contains("\"offer\": true"), "{out}");
    }

    #[test]
    fn apply_refuses_with_exit_1_and_writes_nothing_without_a_key_file() {
        let (dir, env) = home();
        let (code, out) = call(
            &["apply", "--connection", "acct-1=Main"],
            &env,
            dir.path(),
            false,
        );
        assert_eq!(code, 1);
        assert!(out.contains("\"ok\": false"), "{out}");
        assert!(!anthology_helper::config::config_path(&env).exists());
    }

    #[test]
    fn a_role_keeps_a_colon_in_its_model() {
        let (role, endpoint, model) = role(Some("bulk=go:glm-5.3:free")).expect("role");
        assert_eq!(role, Role::Bulk);
        assert_eq!(endpoint, Endpoint::Go);
        assert_eq!(model, "glm-5.3:free");
    }

    #[test]
    fn the_switch_write_sets_helper_true_and_keeps_other_keys() {
        let dir = tempfile::tempdir().expect("tmp");
        fs::create_dir_all(dir.path().join(".claude")).expect("mkdir");
        fs::write(
            dir.path().join(".claude/anthology.json"),
            "{\"rules\": false}\n",
        )
        .expect("write");
        assert_eq!(write_switch(dir.path()), Ok(true));
        assert_eq!(write_switch(dir.path()), Ok(false));
        let text = fs::read_to_string(dir.path().join(".claude/anthology.json")).expect("read");
        assert_eq!(text, "{\n  \"rules\": false,\n  \"helper\": true\n}\n");
    }

    #[test]
    fn opencode_off_the_path_means_no_go() {
        let (_dir, env) = home();
        let env = env.with("PATH", "/nonexistent");
        assert!(!opencode_lists_go(&env));
    }

    /// An `opencode` on the PATH that runs `script` under `sh`.
    fn fake_opencode(env: Env, script: &str) -> (tempfile::TempDir, Env) {
        use std::os::unix::fs::PermissionsExt;
        let bin = tempfile::tempdir().expect("tmp");
        let path = bin.path().join("opencode");
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("write");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod");
        let env = env.with("PATH", &format!("{}:/usr/bin:/bin", bin.path().display()));
        (bin, env)
    }

    #[test]
    fn go_is_seen_only_when_opencode_lists_a_go_model() {
        let (_home, env) = home();
        let (_bin, listed) = fake_opencode(
            env.clone(),
            "echo opencode/big-pickle; echo opencode-go/glm-5.3-flash",
        );
        assert!(opencode_lists_go(&listed));
        let (_bin, other) = fake_opencode(env.clone(), "echo opencode/big-pickle");
        assert!(!opencode_lists_go(&other));
        let (_bin, failing) = fake_opencode(env, "echo opencode-go/glm-5.3-flash; exit 1");
        assert!(!opencode_lists_go(&failing));
    }

    const VAR: &str = "OPENCODE_API_KEY";

    /// A key folder (700) with `k.env` (600), and a saved config without connections.
    fn with_key_and_config(env: &Env) {
        use std::os::unix::fs::PermissionsExt;
        let dir = anthology_helper::keyfile::key_dir(env);
        fs::create_dir_all(&dir).expect("mkdir");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod");
        let file = dir.join("k.env");
        fs::write(&file, format!("{VAR}=not-a-real-key\n")).expect("write");
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("chmod");
        config::save(env, &config::defaults("k.env", VAR, Vec::new(), false)).expect("save");
    }

    fn all_paths(dir: &Path, into: &mut std::collections::BTreeSet<PathBuf>) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            into.insert(path.clone());
            if path.is_dir() {
                all_paths(&path, into);
            }
        }
    }

    #[test]
    fn apply_waits_for_the_config_lock_and_keeps_a_change_made_meanwhile() {
        let (dir, env) = home();
        with_key_and_config(&env);
        let lock = lock_config(&env).expect("lock").expect("a lock file");
        let (sender, receiver) = mpsc::channel();
        let (thread_env, cwd) = (env.clone(), dir.path().to_path_buf());
        let worker = thread::spawn(move || {
            let result = call(
                &["apply", "--connection", "acct-1=Main"],
                &thread_env,
                &cwd,
                false,
            );
            let _ = sender.send(result);
        });
        // What a `connections add` that held the lock first would have saved.
        let mut cfg = config::load(&env).expect("load").expect("config");
        cfg.connections.push(config::Connection {
            id: "other".to_string(),
            label: "Other".to_string(),
            enabled: true,
        });
        config::save(&env, &cfg).expect("save");
        assert!(
            receiver.recv_timeout(Duration::from_millis(500)).is_err(),
            "apply ran while the lock was held"
        );
        drop(lock);
        let (code, out) = receiver
            .recv_timeout(Duration::from_secs(30))
            .expect("apply finished once the lock was free");
        worker.join().expect("worker");
        assert_eq!(code, 0, "{out}");
        let ids: Vec<String> = config::load(&env)
            .expect("load")
            .expect("config")
            .connections
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, ["other", "acct-1"]);
    }

    #[test]
    fn apply_leaves_only_the_config_and_its_lock_under_home() {
        let (dir, env) = home();
        with_key_and_config(&env);
        let mut before = std::collections::BTreeSet::new();
        all_paths(dir.path(), &mut before);
        let (code, out) = call(
            &["apply", "--connection", "acct-1=Main"],
            &env,
            dir.path(),
            false,
        );
        assert_eq!(code, 0, "{out}");
        let mut after = std::collections::BTreeSet::new();
        all_paths(dir.path(), &mut after);
        let new: Vec<&PathBuf> = after.difference(&before).collect();
        assert_eq!(
            new,
            [&anthology_helper::config::helper_dir(&env).join("config.json.lock")]
        );
        assert!(!out.contains("not-a-real-key"));
    }
}
