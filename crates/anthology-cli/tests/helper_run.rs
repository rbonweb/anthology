//! `anthology helper run` (Task 21): the gates, the command line and one job, end to end, against
//! a fake `claude` and a fake `docker` (`tests/data/helper/`). No real Claude Code and no real
//! Docker is ever called: the two fakes are the only ones on the PATH the binary gets.
//!
//! The key below is a canary: a value that must show up nowhere but in its key file.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_core::git::RealGit;
use anthology_helper::config::{self, Connection, defaults};
use anthology_pycompat::json::{self, Value};

const BIN: &str = env!("CARGO_BIN_EXE_anthology");
const CANARY: &str = "canary-key-7f3a9c41e0b2d5a8";

const GATE_REASON_OFF: &str = "helper is off for this repo";
const GATE_REASON_NO_CONFIG: &str = "no helper config; run /anthology:setup";

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/helper")
        .join(name)
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

struct Ran {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Ran {
    /// The one JSON line on stdout, as an object.
    fn result(&self) -> json::Map {
        assert_eq!(
            self.stdout.matches('\n').count(),
            1,
            "stdout is one line: {:?}",
            self.stdout
        );
        assert!(self.stdout.ends_with('\n'), "{:?}", self.stdout);
        let v = json::loads(&self.stdout).expect("stdout is JSON");
        v.as_object().expect("a JSON object").clone()
    }

    fn field(&self, key: &str) -> String {
        match self.result().get(key) {
            Some(Value::Str(s)) => s.clone(),
            other => format!("{other:?}"),
        }
    }
}

/// A scratch world: a home with a mode-600 canary key file, an approved repo that turns the helper
/// on, a saved config, a folder with the two fakes on it, a capture folder for the fake `claude`
/// and a folder for specs and outputs.
struct Rig {
    t: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let rig = Rig {
            t: tempfile::tempdir().unwrap(),
        };
        for d in ["home", "repo", "bin", "cap", "side"] {
            fs::create_dir_all(rig.p(d)).unwrap();
        }
        symlink(data("fake-claude.sh"), rig.p("bin/claude")).unwrap();
        symlink(data("fake-docker.sh"), rig.p("bin/docker")).unwrap();

        let key_dir = rig.p("home/.config/anthology-helper");
        fs::create_dir_all(&key_dir).unwrap();
        fs::set_permissions(&key_dir, fs::Permissions::from_mode(0o700)).unwrap();
        let key_file = key_dir.join("k.env");
        fs::write(&key_file, format!("OPENCODE_API_KEY={CANARY}\n")).unwrap();
        fs::set_permissions(&key_file, fs::Permissions::from_mode(0o600)).unwrap();

        let repo = rig.p("repo");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.email", "dev@example.test"]);
        git(&repo, &["config", "user.name", "Dev"]);
        write(&repo.join("src/lib.rs"), "one\n");
        write(&repo.join("README.md"), "readme\n");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "first"]);
        write(&repo.join(".claude/anthology.json"), "{\"helper\": true}\n");
        anthology_memory::approve::approve(&repo, &rig.env(), &RealGit).expect("approve the repo");

        write(
            &rig.p("side/spec.md"),
            "# Add the parser\n\nMODE:edit\n\nWrite it in src/lib.rs.\n",
        );
        rig
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.t.path().join(rel)
    }

    /// The environment the binary gets, and the one the test reads the same files with.
    fn env(&self) -> Env {
        Env::default()
            .with_os("HOME", self.p("home"))
            .with_os("PATH", self.path())
    }

    fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.p("bin").display())
    }

    /// Saves a config with one enabled connection; `edit` may change it first.
    fn save_config(&self) {
        let mut cfg = defaults(
            "k.env",
            "OPENCODE_API_KEY",
            vec![Connection {
                id: "conn-a".to_string(),
                label: "conn-a".to_string(),
                enabled: true,
            }],
            false,
        );
        cfg.stall_secs = 60;
        cfg.start_secs = 60;
        config::save(&self.env(), &cfg).expect("save the config");
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.args(["helper", "run"])
            .args(args)
            .env_clear()
            .env("HOME", self.p("home"))
            .env("PATH", self.path())
            .env("TMPDIR", self.p("cap"))
            .current_dir(self.p("repo"))
            .stdin(Stdio::null());
        cmd
    }

    fn run(&self, args: &[&str]) -> Ran {
        let out = self.command(args).output().expect("run anthology");
        Ran {
            code: out.status.code().expect("exit code"),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        }
    }

    /// A write job on `src/lib.rs` with a test command.
    fn job(&self) -> Vec<String> {
        let spec = self.p("side/spec.md");
        [
            "--mode",
            "write",
            "--spec",
            spec.to_str().unwrap(),
            "--scope",
            "src/lib.rs",
            "--test",
            "true",
            "--test-image",
            "test-image:1",
        ]
        .map(String::from)
        .into()
    }

    fn run_job(&self, extra: &[&str]) -> Ran {
        let mut args = self.job();
        args.extend(extra.iter().map(|s| (*s).to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.run(&args)
    }

    /// Whether the fake `claude` was ever started.
    fn claude_started(&self) -> bool {
        self.p("cap/argv").exists()
    }

    fn helper_dir(&self) -> PathBuf {
        self.p("home/.claude/anthology/helper")
    }
}

/// Every file under `root` with its bytes; a missing `root` is empty.
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                todo.push(path);
            } else if kind.is_file() {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    out
}

/// Every entry under `root`, folders included, relative to it.
fn entries(root: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(dir) = todo.pop() {
        let Ok(items) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in items.flatten() {
            let path = entry.path();
            out.insert(path.strip_prefix(root).unwrap().to_path_buf());
            if entry.file_type().unwrap().is_dir() {
                todo.push(path);
            }
        }
    }
    out
}

#[test]
fn no_config_is_unavailable_even_with_claude_signed_in() {
    let rig = Rig::new();
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    assert_eq!(ran.field("reason"), GATE_REASON_NO_CONFIG);
    assert!(!rig.claude_started(), "nothing starts when a gate fails");
}

#[test]
fn the_switch_off_is_unavailable() {
    let rig = Rig::new();
    rig.save_config();
    write(
        &rig.p("repo/.claude/anthology.json"),
        "{\"helper\": false}\n",
    );
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    assert_eq!(ran.field("reason"), GATE_REASON_OFF);
    assert!(!rig.claude_started());
    assert!(
        !rig.p("bin/calls").exists(),
        "a switch that is off never starts docker"
    );
}

#[test]
fn a_wrong_key_mode_is_unavailable() {
    let rig = Rig::new();
    rig.save_config();
    let key_file = rig.p("home/.config/anthology-helper/k.env");
    fs::set_permissions(&key_file, fs::Permissions::from_mode(0o644)).unwrap();
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    let reason = ran.field("reason");
    assert!(
        reason.starts_with("key file: ") && reason.contains("mode 644"),
        "{reason}"
    );
    assert!(!ran.stdout.contains(CANARY));
    assert!(!rig.claude_started());
}

#[test]
fn a_missing_claude_or_a_stopped_docker_is_unavailable() {
    let rig = Rig::new();
    rig.save_config();

    // Docker's own answer: the daemon is not running.
    fs::write(rig.p("bin/docker-down"), "").unwrap();
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("reason"), "Docker is not running");
    fs::remove_file(rig.p("bin/docker-down")).unwrap();

    // No `claude` on the PATH.
    fs::remove_file(rig.p("bin/claude")).unwrap();
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("reason"), "claude not found");
    assert!(!rig.claude_started());
}

#[test]
fn a_done_job_prints_one_json_line_and_exits_zero() {
    let rig = Rig::new();
    rig.save_config();
    let ran = rig.run_job(&[]);
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    assert_eq!(ran.field("status"), "done", "{}", ran.stdout);
    assert_eq!(ran.field("mode"), "write");
    assert_eq!(ran.field("tests"), "passed");
    assert_eq!(ran.field("connection"), "conn-a");
    assert!(ran.field("branch").starts_with("helper/"), "{}", ran.stdout);
    assert!(
        matches!(ran.result().get("commit"), Some(Value::Str(s)) if !s.is_empty()),
        "{}",
        ran.stdout
    );
    assert_eq!(ran.stderr, "");
    // The worker ran with the helper's key, on the connection's model, and its tests ran in the
    // fake Docker on the image asked for.
    assert_eq!(
        fs::read_to_string(rig.p("cap/helper")).unwrap(),
        "helper-ok\n"
    );
    let argv = fs::read_to_string(rig.p("cap/argv")).unwrap();
    assert!(argv.contains("conn-a/claude-haiku-5-5"), "{argv}");
    let calls = fs::read_to_string(rig.p("bin/calls")).unwrap();
    assert!(calls.lines().any(|l| l == "info"), "{calls}");
    assert!(
        calls
            .lines()
            .any(|l| l.starts_with("run ") && l.contains("test-image:1")),
        "{calls}"
    );
}

#[test]
fn a_read_job_writes_its_answer_under_the_helper_folder_and_names_it_in_out() {
    let rig = Rig::new();
    rig.save_config();
    let spec = rig.p("side/spec.md");
    let ran = rig.run(&[
        "--mode",
        "read",
        "--spec",
        spec.to_str().unwrap(),
        "--scope",
        "src",
    ]);
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    assert_eq!(ran.field("status"), "done", "{}", ran.stdout);
    let out = PathBuf::from(ran.field("out"));
    assert_eq!(out.parent().unwrap(), rig.helper_dir().join("out"));
    assert_eq!(out.extension().and_then(|e| e.to_str()), Some("md"));
    assert_eq!(fs::read_to_string(&out).unwrap(), "ok");
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&out), 0o600);
    assert_eq!(mode(out.parent().unwrap()), 0o700);
}

#[test]
fn out_is_a_usage_error_that_points_to_the_result() {
    let rig = Rig::new();
    rig.save_config();
    let spec = rig.p("side/spec.md");
    // A path that would be a fine place to write for the old flag: it must stay untouched.
    let target = rig.p("home/.zshrc");
    fs::write(&target, "mine\n").unwrap();
    let target_text = target.to_str().unwrap();
    let joined = format!("--out={target_text}");
    let base = [
        "--mode",
        "read",
        "--spec",
        spec.to_str().unwrap(),
        "--scope",
        "src",
    ];
    for tail in [vec!["--out", target_text], vec![joined.as_str()]] {
        let args: Vec<&str> = base.iter().copied().chain(tail).collect();
        let ran = rig.run(&args);
        assert_eq!(ran.code, 2, "{args:?}: {} {}", ran.stdout, ran.stderr);
        assert_eq!(ran.stdout, "", "{args:?}");
        assert!(
            ran.stderr.contains("result's `out` field"),
            "the text says where the answer is: {}",
            ran.stderr
        );
        assert!(
            ran.stderr.contains("usage: anthology helper run"),
            "{}",
            ran.stderr
        );
    }
    assert_eq!(fs::read_to_string(&target).unwrap(), "mine\n");
    assert!(!rig.claude_started());
}

#[test]
fn the_add_on_rule_holds() {
    let rig = Rig::new();
    rig.save_config();
    // The user's own Claude Code setup: a gateway in the user settings, project settings in the
    // repo, and a login in ~/.claude.json. The helper must leave all of it as it is.
    let fixtures = [
        (
            "home/.claude/settings.json",
            "{\"env\":{\"ANTHROPIC_BASE_URL\":\"https://gateway.example.test\",\"ANTHROPIC_AUTH_TOKEN\":\"gateway-token\"}}\n",
        ),
        (
            "repo/.claude/settings.json",
            "{\"permissions\":{\"allow\":[\"Bash(ls)\"]}}\n",
        ),
        (
            "repo/.claude/settings.local.json",
            "{\"env\":{\"LOCAL_ONLY\":\"1\"}}\n",
        ),
        (
            "home/.claude.json",
            "{\"oauthAccount\":{\"emailAddress\":\"user@example.test\"},\"userID\":\"u-123\",\"projects\":{}}\n",
        ),
        ("home/.claude/projects/-earlier/session.jsonl", "{}\n"),
    ];
    for (rel, text) in fixtures {
        write(&rig.p(rel), text);
    }
    let before: Vec<Vec<u8>> = fixtures
        .iter()
        .map(|(rel, _)| fs::read(rig.p(rel)).unwrap())
        .collect();
    let projects_before = entries(&rig.p("home/.claude/projects"));

    let ran = rig.run_job(&[]);
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    assert_eq!(ran.field("status"), "done", "{}", ran.stdout);

    for ((rel, _), want) in fixtures.iter().zip(&before) {
        assert_eq!(&fs::read(rig.p(rel)).unwrap(), want, "{rel} changed");
    }
    assert_eq!(
        entries(&rig.p("home/.claude/projects")),
        projects_before,
        "a run adds nothing under ~/.claude/projects/"
    );
}

/// `setup apply --check` and `setup preview --check` ask the Console and nothing else: no `claude`
/// starts, so no `~/.claude/projects/<folder key>/memory/` folder appears (a started `claude`, the
/// fake one here, makes one in every working folder). Nothing listens on port 1, so each check
/// reads as down, which is all this test needs. It needs `ANTHOLOGY_HELPER_TEST_CONSOLE`, which only
/// a debug build reads: a release build would send the key to the real console, so the test does
/// not exist there.
#[cfg(debug_assertions)]
#[test]
fn a_setup_check_starts_no_claude_and_leaves_no_project_folder() {
    let rig = Rig::new();
    for mode in ["apply", "preview"] {
        let out = Command::new(BIN)
            .args(["helper", "setup", mode, "--check"])
            .args(["--key-file", "k.env", "--key-var", "OPENCODE_API_KEY"])
            .args(["--connection", "conn-a=Main"])
            .env_clear()
            .env("HOME", rig.p("home"))
            .env("PATH", rig.path())
            .env("TMPDIR", rig.p("cap"))
            .env("ANTHOLOGY_HELPER_TEST_CONSOLE", "http://127.0.0.1:1")
            .current_dir(rig.p("repo"))
            .stdin(Stdio::null())
            .output()
            .expect("run anthology");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{mode}: {stdout}");
        assert!(
            stdout.contains("\"reason\""),
            "{mode} made no check call: {stdout}"
        );
        assert!(!rig.claude_started(), "{mode} started claude");
        assert_eq!(
            entries(&rig.p("home/.claude/projects")),
            BTreeSet::new(),
            "{mode} left a folder under ~/.claude/projects/"
        );
    }
}

#[test]
fn the_canary_key_is_absent_everywhere() {
    let rig = Rig::new();
    rig.save_config();
    let ran = rig.run_job(&[]);
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    let worktree = PathBuf::from(ran.field("worktree"));
    assert!(worktree.is_dir(), "{}", ran.stdout);
    assert!(!ran.stdout.contains(CANARY));
    assert!(!ran.stderr.contains(CANARY));

    // The helper's state folder (log, record, spend, config, run folder), the worktree, and
    // what the fake worker captured of its own command line, environment and input.
    let mut seen = 0;
    let state = rig.helper_dir();
    let calls = rig.p("bin");
    for root in [
        state.as_path(),
        worktree.as_path(),
        rig.p("cap").as_path(),
        calls.as_path(),
    ] {
        for (path, bytes) in files(root) {
            seen += 1;
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains(CANARY), "the key is in {}", path.display());
        }
    }
    assert!(seen > 5, "the scan looked at {seen} files");
    assert!(state.join("config.json").exists());
    assert!(
        files(&state)
            .keys()
            .any(|p| p.file_name().is_some_and(|n| n == "log.jsonl")),
        "the run log is among them"
    );
}

#[test]
fn bad_flags_are_usage_errors() {
    let rig = Rig::new();
    rig.save_config();
    let spec = rig.p("side/spec.md");
    let spec = spec.to_str().unwrap();
    let cases: Vec<(&str, Vec<&str>)> = vec![
        ("no flags at all", vec![]),
        ("an unknown flag", vec!["--nope"]),
        (
            "an unknown mode",
            vec!["--mode", "sideways", "--spec", spec, "--scope", "src"],
        ),
        (
            "an unknown role",
            vec![
                "--mode", "write", "--spec", spec, "--scope", "src", "--role", "boss",
            ],
        ),
        ("no mode", vec!["--spec", spec, "--scope", "src"]),
        ("no spec", vec!["--mode", "write", "--scope", "src"]),
        ("no scope", vec!["--mode", "write", "--spec", spec]),
        (
            "a scope that climbs out",
            vec!["--mode", "write", "--spec", spec, "--scope", "../x"],
        ),
        (
            "a flag without its value",
            vec!["--mode", "write", "--spec", spec, "--scope"],
        ),
        (
            "--test without --test-image",
            vec![
                "--mode", "write", "--spec", spec, "--scope", "src", "--test", "make",
            ],
        ),
        (
            "--test-image without --test",
            vec![
                "--mode",
                "write",
                "--spec",
                spec,
                "--scope",
                "src",
                "--test-image",
                "img",
            ],
        ),
        (
            "--out, which no longer exists",
            vec![
                "--mode", "read", "--spec", spec, "--scope", "src", "--out", "x.md",
            ],
        ),
        (
            "--folder on a write job",
            vec![
                "--mode", "write", "--spec", spec, "--scope", "src", "--folder", "src",
            ],
        ),
        (
            "an MCP tool that is not server/tool",
            vec![
                "--mode",
                "write",
                "--spec",
                spec,
                "--scope",
                "src",
                "--mcp-tool",
                "justaname",
            ],
        ),
        (
            "a --base that git would read as an option",
            vec![
                "--mode",
                "write",
                "--spec",
                spec,
                "--scope",
                "src",
                "--base",
                "--output=x",
            ],
        ),
        (
            "a stray argument",
            vec!["--mode", "write", "--spec", spec, "--scope", "src", "extra"],
        ),
    ];
    for (what, args) in cases {
        let ran = rig.run(&args);
        assert_eq!(ran.code, 2, "{what}: {} {}", ran.stdout, ran.stderr);
        assert!(
            ran.stderr.starts_with("anthology: "),
            "{what}: {}",
            ran.stderr
        );
        // Every usage error of `run` prints the flags of `run`, not the top-level usage.
        assert!(
            ran.stderr
                .contains("usage: anthology helper run --mode write|read"),
            "{what}: {}",
            ran.stderr
        );
        assert_eq!(ran.stdout, "", "{what}");
    }
    let folder_on_write = rig.run(&[
        "--mode", "write", "--spec", spec, "--scope", "src", "--folder", "src",
    ]);
    assert!(
        folder_on_write
            .stderr
            .contains("write jobs run on the current repo; drop --folder"),
        "{}",
        folder_on_write.stderr
    );
    assert!(!rig.claude_started(), "a usage error starts nothing");
    assert!(
        !rig.helper_dir().join("runs").exists(),
        "a usage error makes no run folder"
    );
}

#[test]
fn untrusted_is_unavailable_for_now() {
    let rig = Rig::new();
    rig.save_config();
    let ran = rig.run_job(&["--untrusted"]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    assert_eq!(
        ran.field("reason"),
        "untrusted folders are not supported yet"
    );
    assert!(!rig.claude_started());

    // A folder outside the approved repo is the same.
    let outside = rig.p("side");
    let spec = rig.p("side/spec.md");
    let ran = rig.run(&[
        "--mode",
        "read",
        "--spec",
        spec.to_str().unwrap(),
        "--scope",
        "src",
        "--folder",
        outside.to_str().unwrap(),
    ]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(
        ran.field("reason"),
        "untrusted folders are not supported yet"
    );
    assert!(!rig.claude_started());
}

#[test]
fn a_key_folder_that_is_not_700_is_unavailable() {
    let rig = Rig::new();
    rig.save_config();
    let dir = rig.p("home/.config/anthology-helper");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    let ran = rig.run_job(&[]);
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    let reason = ran.field("reason");
    assert!(
        reason.starts_with("key file: ") && reason.contains("755"),
        "{reason}"
    );
    assert!(!rig.claude_started());
}

#[test]
fn a_run_leaves_absent_user_files_absent() {
    let rig = Rig::new();
    rig.save_config();
    let ran = rig.run_job(&[]);
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    for rel in [
        "home/.claude.json",
        "home/.claude/settings.json",
        "home/.claude/settings.local.json",
        "repo/.claude/settings.json",
        "repo/.claude/settings.local.json",
    ] {
        assert!(!rig.p(rel).exists(), "{rel} appeared");
    }
}

/// A read job over `scope` in `folder`.
fn read_in(rig: &Rig, folder: &Path, scope: &str) -> Ran {
    let spec = rig.p("side/spec.md");
    rig.run(&[
        "--mode",
        "read",
        "--spec",
        spec.to_str().unwrap(),
        "--scope",
        scope,
        "--folder",
        folder.to_str().unwrap(),
    ])
}

const UNTRUSTED_REASON: &str = "untrusted folders are not supported yet";

#[test]
fn a_folder_inside_the_approved_repo_is_trusted() {
    let rig = Rig::new();
    rig.save_config();
    let ran = read_in(&rig, &rig.p("repo/src"), "lib.rs");
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    assert_eq!(ran.field("status"), "done", "{}", ran.stdout);
}

#[test]
fn a_repo_nested_in_the_approved_one_is_untrusted_unless_it_is_approved() {
    let rig = Rig::new();
    rig.save_config();
    let nested = rig.p("repo/vendor/nested");
    fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "-q", "-b", "main"]);
    // Its own file says the helper is on; nobody approved the repo.
    write(
        &nested.join(".claude/anthology.json"),
        "{\"helper\": true}\n",
    );
    write(&nested.join("lib.rs"), "one\n");
    let ran = read_in(&rig, &nested, "lib.rs");
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    assert_eq!(ran.field("reason"), UNTRUSTED_REASON);
    assert!(!rig.claude_started());
}

#[test]
fn another_approved_repo_with_the_helper_on_is_trusted() {
    let rig = Rig::new();
    rig.save_config();
    let other = rig.p("other");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "-q", "-b", "main"]);
    write(&other.join("lib.rs"), "one\n");
    write(
        &other.join(".claude/anthology.json"),
        "{\"helper\": true}\n",
    );
    anthology_memory::approve::approve(&other, &rig.env(), &RealGit).expect("approve");
    let ran = read_in(&rig, &other, "lib.rs");
    assert_eq!(
        ran.code, 0,
        "stdout {:?} stderr {:?}",
        ran.stdout, ran.stderr
    );
    assert_eq!(ran.field("status"), "done", "{}", ran.stdout);
}

#[test]
fn a_link_that_points_out_of_the_repo_is_untrusted() {
    let rig = Rig::new();
    rig.save_config();
    write(&rig.p("side/lib.rs"), "one\n");
    symlink(rig.p("side"), rig.p("repo/outside")).unwrap();
    let ran = read_in(&rig, &rig.p("repo/outside"), "lib.rs");
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("reason"), UNTRUSTED_REASON);
    assert!(!rig.claude_started());
}

#[test]
fn a_folder_that_is_not_there_is_unavailable_as_not_found() {
    let rig = Rig::new();
    rig.save_config();
    let ran = read_in(&rig, &rig.p("repo/nope"), "lib.rs");
    assert_eq!(ran.code, 4, "{}", ran.stderr);
    assert_eq!(ran.field("status"), "unavailable");
    assert_eq!(ran.field("reason"), "folder not found");
    assert!(!rig.claude_started());
}

#[test]
fn a_spec_or_an_input_that_is_the_key_file_gives_no_key() {
    let rig = Rig::new();
    rig.save_config();
    let key_file = rig.p("home/.config/anthology-helper/k.env");
    let key_file = key_file.to_str().unwrap();
    let spec = rig.p("side/spec.md");
    let as_spec = [
        "--mode",
        "write",
        "--spec",
        key_file,
        "--scope",
        "src/lib.rs",
    ];
    let as_input = [
        "--mode",
        "write",
        "--spec",
        spec.to_str().unwrap(),
        "--scope",
        "src/lib.rs",
        "--input",
        key_file,
    ];
    for args in [&as_spec[..], &as_input[..]] {
        let ran = rig.run(args);
        assert_eq!(ran.code, 4, "{args:?}: {}", ran.stderr);
        assert_eq!(ran.field("status"), "unavailable", "{args:?}");
        assert!(!ran.stdout.contains(CANARY), "{args:?}");
        assert!(!ran.stderr.contains(CANARY), "{args:?}");
        assert!(!rig.claude_started(), "{args:?}");
        for (path, bytes) in files(&rig.helper_dir()) {
            assert!(
                !String::from_utf8_lossy(&bytes).contains(CANARY),
                "the key is in {}",
                path.display()
            );
        }
    }
}

/// Whether process `pid` still runs: a zombie that nobody reaped does not.
fn alive(pid: &str) -> bool {
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        let after = stat.rsplit(')').next().unwrap_or("");
        return !after.trim_start().starts_with('Z');
    }
    Command::new("sh")
        .args(["-c", "kill -0 \"$1\"", "sh", pid])
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_termination_signal_stops_the_worker_before_the_helper_exits() {
    let rig = Rig::new();
    rig.save_config();
    write(&rig.p("side/hang.md"), "# Hang\n\nMODE:hang\n");
    let spec = rig.p("side/hang.md");
    let mut child = rig
        .command(&[
            "--mode",
            "write",
            "--spec",
            spec.to_str().unwrap(),
            "--scope",
            "src/lib.rs",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start anthology");
    wait_for("the worker's sleep", || rig.p("cap/sleep.pid").exists());
    let worker = fs::read_to_string(rig.p("cap/claude.pid")).unwrap();
    let sleeper = fs::read_to_string(rig.p("cap/sleep.pid")).unwrap();
    let (worker, sleeper) = (worker.trim(), sleeper.trim());
    assert!(alive(worker) && alive(sleeper));

    let signaled = Command::new("sh")
        .args(["-c", "kill -TERM \"$1\"", "sh", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(signaled.success());
    let mut status = None;
    wait_for("the helper to exit", || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    // A shell reports a death by SIGTERM as 128 + 15.
    assert_eq!(status.unwrap().code(), Some(143));
    wait_for("the worker to be gone", || {
        !alive(worker) && !alive(sleeper)
    });
    // The run's own files went with it.
    let leftovers: Vec<PathBuf> = files(&rig.helper_dir())
        .into_keys()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n == "settings.json" || n == "worker.pgid")
                || p.parent().is_some_and(|d| d.ends_with("keyhelpers"))
        })
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

/// The files a run makes for itself and must not leave: the key helper, settings, MCP subset and
/// test wrapper of the run, the worker record, and the input copies.
fn run_leftovers(rig: &Rig) -> Vec<PathBuf> {
    let mut left: Vec<PathBuf> = files(&rig.helper_dir())
        .into_keys()
        .filter(|p| {
            p.file_name().is_some_and(|n| {
                ["settings.json", "mcp.json", "run-tests", "worker.pgid"]
                    .iter()
                    .any(|f| n == *f)
            }) || p.parent().is_some_and(|d| d.ends_with("keyhelpers"))
        })
        .collect();
    left.extend(
        entries(&rig.helper_dir().join("inputs"))
            .into_iter()
            .map(|p| PathBuf::from("inputs").join(p)),
    );
    left
}

/// Sends SIGTERM to `child`.
fn term(child: &std::process::Child) {
    let signaled = Command::new("sh")
        .args(["-c", "kill -TERM \"$1\"", "sh", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(signaled.success());
}

/// A write job that is in its test phase: the fake Docker holds the test run until it is killed,
/// and the job has a worktree, an input copy and a key helper.
fn job_in_its_tests(rig: &Rig) -> std::process::Child {
    rig.save_config();
    fs::write(rig.p("bin/docker-block"), "").unwrap();
    write(&rig.p("side/note.txt"), "an input file\n");
    let note = rig.p("side/note.txt");
    let mut args = rig.job();
    args.extend(["--input".to_string(), note.to_str().unwrap().to_string()]);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let child = rig
        .command(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("start anthology");
    wait_for("the test run to start", || {
        rig.p("bin/run-started").exists()
    });
    assert!(
        entries(&rig.helper_dir().join("inputs")).len() == 2,
        "the input copy is made (its folder and the file)"
    );
    assert!(
        fs::read_dir(rig.p("repo/.claude/worktrees"))
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("helper-")),
        "a worktree exists"
    );
    assert!(
        !run_leftovers(rig).is_empty(),
        "the run has files that cleanup must remove"
    );
    child
}

#[test]
fn a_termination_signal_during_the_tests_ends_the_job_clean() {
    interrupt_the_tests(0);
}

#[test]
fn a_relayed_repeat_of_the_signal_changes_nothing() {
    // npm, make or a closing terminal send the same stop twice, a moment apart.
    interrupt_the_tests(2);
}

#[test]
fn a_late_second_signal_cleans_up_before_the_process_exits() {
    let rig = Rig::new();
    // The label search takes far longer than the second signal needs: the job is still busy
    // stopping its containers when the user signals again.
    fs::write(rig.p("bin/docker-slow-ps"), "").unwrap();
    let mut child = job_in_its_tests(&rig);
    let first = Instant::now();
    term(&child);
    std::thread::sleep(Duration::from_millis(3500));
    term(&child);
    let mut status = None;
    wait_for("the helper to exit", || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    assert_eq!(status.unwrap().code(), Some(143));
    // The job's own search would have held it for 20 s: it was the second signal that ended it.
    assert!(
        first.elapsed() < Duration::from_secs(15),
        "{:?}",
        first.elapsed()
    );
    assert_eq!(run_leftovers(&rig), Vec::<PathBuf>::new());
    let calls = fs::read_to_string(rig.p("bin/calls")).unwrap();
    assert!(
        calls.lines().filter(|l| l.starts_with("ps -q")).count() >= 2,
        "the second signal looked for the containers too: {calls}"
    );
}

fn interrupt_the_tests(repeats: u32) {
    let rig = Rig::new();
    let mut child = job_in_its_tests(&rig);
    term(&child);
    for _ in 0..repeats {
        std::thread::sleep(Duration::from_millis(100));
        term(&child);
    }
    let mut status = None;
    wait_for("the helper to exit", || {
        status = child.try_wait().unwrap();
        status.is_some()
    });
    assert_eq!(status.unwrap().code(), Some(143));
    let mut stdout = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut stdout).unwrap();
    let ran = Ran {
        code: 143,
        stdout,
        stderr: String::new(),
    };
    assert_eq!(ran.field("status"), "failed", "{}", ran.stdout);
    assert_eq!(ran.field("reason"), "interrupted");
    assert!(matches!(ran.result().get("worktree"), Some(Value::Null)));

    assert_eq!(run_leftovers(&rig), Vec::<PathBuf>::new());
    assert!(
        !rig.helper_dir().join("record.json").exists(),
        "an interrupted job leaves no record entry"
    );
    // No worktree, no branch.
    let listed = Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(rig.p("repo"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .filter(|l| l.starts_with("worktree "))
            .count(),
        1,
        "only the main worktree is left"
    );
    let branches = Command::new("git")
        .args(["branch", "--list", "helper/*"])
        .current_dir(rig.p("repo"))
        .output()
        .unwrap();
    assert!(branches.stdout.is_empty(), "a helper branch is left");
    // The test containers were found by their label and killed.
    let calls = fs::read_to_string(rig.p("bin/calls")).unwrap();
    assert!(
        calls
            .lines()
            .any(|l| l.starts_with("ps -q --filter label=anthology-helper-run=")),
        "{calls}"
    );
    assert!(calls.lines().any(|l| l == "kill abc123"), "{calls}");
}
