//! The job runner and its failover chain (Task 20): a scripted engine that can write files into the
//! job folder, a scripted test runner, a real temp repo and a temp home.
//!
//! The key, the provider ids and the file contents below are test data.

#[path = "support/fake_engine.rs"]
mod fake_engine;

use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::brief::brief;
use anthology_helper::config::{
    Connection, EngineKind, HelperConfig, Mode, QuotaBehavior, Role, RoleSpec, defaults,
};
use anthology_helper::container::{Ids, TestOutcome, TestRunner, TestSpec, folder_ids};
use anthology_helper::engine::{Engine, EngineJob, EngineRun};
use anthology_helper::http::Endpoints;
use anthology_helper::keyfile::{self, Secret};
use anthology_helper::mcp::McpTool;
use anthology_helper::pairing::Endpoint;
use anthology_helper::record::{self, Outcome};
use anthology_helper::result::{JobResult, Status, exit_code};
use anthology_helper::run::{Deps, JobArgs, run_job};
use anthology_helper::scope::parse_scope;
use anthology_helper::{spend, status};
use anthology_pycompat::json;
use anthology_testkit::http::{Route, TestServer};

use fake_engine::{FakeEngine, fixture_lines};

/// 2026-12-05T10:00:00Z
const NOW: i64 = 1_796_464_800;
const KEY_VALUE: &str = "sk-test-canary-0123456789abcdef";
const FIXTURE_MODEL: &str = "spike-provider/claude-haiku-5-5";
/// The reset time written in the text of the `quota-429` fixture.
const QUOTA_RESET: &str = "2026-12-05T18:00:00Z";

fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// One scripted engine start: files to write into the job folder, then a stream to replay.
#[derive(Clone)]
struct Script {
    writes: Vec<(String, String)>,
    /// Folders copied whole into the job folder: (source, path in the job folder).
    copies: Vec<(PathBuf, String)>,
    stream: FakeEngine,
    detach_worktree: bool,
    break_git: bool,
    panics: bool,
}

impl Script {
    fn new(stream: FakeEngine) -> Script {
        Script {
            writes: Vec::new(),
            copies: Vec::new(),
            stream,
            detach_worktree: false,
            break_git: false,
            panics: false,
        }
    }

    fn copying(mut self, src: &Path, rel: &str) -> Script {
        self.copies.push((src.to_path_buf(), rel.to_string()));
        self
    }

    fn writing(mut self, rel: &str, text: &str) -> Script {
        self.writes.push((rel.to_string(), text.to_string()));
        self
    }
}

/// The lines of a fixture with the model of the init line set to `model`.
fn lines_for(name: &str, model: &str) -> Vec<String> {
    fixture_lines(name)
        .into_iter()
        .map(|l| l.replace(FIXTURE_MODEL, model))
        .collect()
}

fn ok(model: &str) -> Script {
    Script::new(FakeEngine::from_lines(&lines_for("ok", model)))
}

fn failure(name: &str, model: &str) -> Script {
    Script::new(FakeEngine::from_lines(&lines_for(name, model)))
}

/// A 429 whose first sign is the error message that names the time the limit lifts: the capture's
/// `api_retry` lines (which name no time, and which Claude Code prints first) are left out.
fn quota_naming(model: &str, when: &str) -> Script {
    let lines: Vec<String> = lines_for("quota-429", model)
        .into_iter()
        .filter(|l| !l.contains("\"subtype\":\"api_retry\""))
        .map(|l| l.replace(QUOTA_RESET, when))
        .collect();
    assert!(
        lines.iter().any(|l| l.contains(when)),
        "the fixture changed"
    );
    Script::new(FakeEngine::from_lines(&lines))
}

/// The worker starts, then says nothing for ever.
fn hangs_before_working(model: &str) -> Script {
    Script::new(
        FakeEngine::from_lines(&lines_for("hang-before-first", model))
            .without_end()
            .hang(),
    )
}

/// The worker starts, sends one model message, then says nothing for ever.
fn stalls_while_working(model: &str) -> Script {
    let mut lines: Vec<String> = Vec::new();
    for line in lines_for("ok", model) {
        let model_message = line.starts_with("{\"type\":\"assistant\"");
        lines.push(line);
        if model_message {
            break;
        }
    }
    Script::new(FakeEngine::from_lines(&lines).without_end().hang())
}

/// An engine that plays one script per start (the last one again when they run out) and keeps
/// every job it was given.
#[derive(Default)]
struct ScriptEngine {
    scripts: Mutex<VecDeque<Script>>,
    last: Mutex<Option<Script>>,
    starts: AtomicUsize,
    jobs: Mutex<Vec<EngineJob>>,
    /// Like the real engine: `settings.json` and the MCP subset go when a worker is stopped.
    deletes_on_stop: bool,
    /// Set when a worker is stopped.
    flag_on_stop: Option<Arc<AtomicBool>>,
    /// For each start: did the MCP subset the job names exist?
    mcp_present: Mutex<Vec<Option<bool>>>,
    /// The `run-tests` wrapper as it was at each start.
    wrappers: Mutex<Vec<String>>,
}

/// A run that deletes the files the real engine deletes when it reaps the worker.
struct DeletingRun {
    inner: Box<dyn EngineRun>,
    files: Vec<PathBuf>,
    /// Set when the worker is stopped (a stop signal that comes between two phases).
    flag_on_stop: Option<Arc<AtomicBool>>,
}

impl EngineRun for DeletingRun {
    fn next(&mut self, window: Duration) -> anthology_helper::engine::Next {
        self.inner.next(window)
    }

    fn stop(&mut self) {
        self.inner.stop();
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
        if let Some(flag) = &self.flag_on_stop {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

impl ScriptEngine {
    fn new(scripts: Vec<Script>) -> ScriptEngine {
        ScriptEngine {
            scripts: Mutex::new(scripts.into()),
            ..ScriptEngine::default()
        }
    }

    fn deleting(mut self) -> ScriptEngine {
        self.deletes_on_stop = true;
        self
    }

    fn setting_on_stop(mut self, flag: &Arc<AtomicBool>) -> ScriptEngine {
        self.flag_on_stop = Some(Arc::clone(flag));
        self
    }

    fn mcp_present(&self) -> Vec<Option<bool>> {
        self.mcp_present.lock().unwrap().clone()
    }

    fn starts(&self) -> usize {
        self.starts.load(Ordering::SeqCst)
    }

    fn jobs(&self) -> Vec<EngineJob> {
        self.jobs.lock().unwrap().clone()
    }
}

impl Engine for ScriptEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::ClaudeCode
    }

    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String> {
        self.starts.fetch_add(1, Ordering::SeqCst);
        self.jobs.lock().unwrap().push(job.clone());
        let script = {
            let mut queue = self.scripts.lock().unwrap();
            let mut last = self.last.lock().unwrap();
            if let Some(next) = queue.pop_front() {
                *last = Some(next);
            }
            last.clone().expect("a script for this start")
        };
        self.mcp_present
            .lock()
            .unwrap()
            .push(job.mcp_config.as_ref().map(|p| p.exists()));
        // What the real engine writes for each start.
        write(&job.run_dir.join("settings.json"), "{}\n");
        for (rel, text) in &script.writes {
            write(&job.folder.join(rel), text);
        }
        for (src, rel) in &script.copies {
            let dst = job.folder.join(rel);
            std::fs::create_dir_all(&dst).unwrap();
            let status = Command::new("cp")
                .arg("-R")
                .arg(format!("{}/.", src.display()))
                .arg(&dst)
                .status()
                .expect("cp runs");
            assert!(status.success());
        }
        if script.detach_worktree {
            // Git no longer lists the folder on its branch, so `discard` refuses it.
            git(&job.folder, &["checkout", "-q", "--detach"]);
        }
        if script.break_git {
            // Git cannot read this worktree's own git directory any more.
            let dir = git(&job.folder, &["rev-parse", "--absolute-git-dir"]);
            std::fs::remove_file(Path::new(dir.trim()).join("HEAD")).unwrap();
        }
        if let Ok(text) = std::fs::read_to_string(job.run_dir.join("run-tests")) {
            self.wrappers.lock().unwrap().push(text);
        }
        if script.panics {
            panic!("the engine died");
        }
        let run: Box<dyn EngineRun> = Box::new(script.stream.run());
        if !self.deletes_on_stop && self.flag_on_stop.is_none() {
            return Ok(run);
        }
        let mut files = Vec::new();
        if self.deletes_on_stop {
            files.push(job.run_dir.join("settings.json"));
            files.extend(job.mcp_config.clone());
        }
        Ok(Box::new(DeletingRun {
            inner: run,
            files,
            flag_on_stop: self.flag_on_stop.clone(),
        }))
    }
}

/// A test runner that answers from a list (a pass when the list is empty) and keeps what it was
/// asked.
#[derive(Default)]
struct FakeTests {
    answers: Mutex<VecDeque<TestOutcome>>,
    calls: AtomicUsize,
    /// Per call: the files that run writes into the folder.
    leaves: Mutex<VecDeque<Vec<(String, String)>>>,
    /// A run that blocks until the cancel flag is set (a test that never ends).
    blocks: bool,
    /// Set when a run ends (a stop signal that comes between two phases).
    flag_after: Option<Arc<AtomicBool>>,
    /// How many runs were stopped by the flag.
    stopped: AtomicUsize,
    /// What the runner says about the job folder's owner and groups; the real folder's when `None`.
    ids: Option<fn(&Path) -> std::io::Result<Ids>>,
}

/// A job folder in the root group (gid 0), owned by uid 1000; the user's own group is 20.
fn root_group_folder(_: &Path) -> std::io::Result<Ids> {
    Ok(Ids {
        uid: 1000,
        gid: 0,
        user_gid: 20,
    })
}

/// The same, for a user whose own group is root's too.
fn root_group_user(_: &Path) -> std::io::Result<Ids> {
    Ok(Ids {
        uid: 1000,
        gid: 0,
        user_gid: 0,
    })
}

impl FakeTests {
    fn with_ids(mut self, ids: fn(&Path) -> std::io::Result<Ids>) -> FakeTests {
        self.ids = Some(ids);
        self
    }

    fn blocking(mut self) -> FakeTests {
        self.blocks = true;
        self
    }

    fn setting_after(mut self, flag: &Arc<AtomicBool>) -> FakeTests {
        self.flag_after = Some(Arc::clone(flag));
        self
    }

    fn new(answers: Vec<TestOutcome>) -> FakeTests {
        FakeTests {
            answers: Mutex::new(answers.into()),
            ..FakeTests::default()
        }
    }

    fn leaving(self, per_call: Vec<Vec<(&str, &str)>>) -> FakeTests {
        *self.leaves.lock().unwrap() = per_call
            .into_iter()
            .map(|files| {
                files
                    .into_iter()
                    .map(|(p, t)| (p.to_string(), t.to_string()))
                    .collect()
            })
            .collect();
        self
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

fn pass() -> TestOutcome {
    TestOutcome {
        passed: true,
        stalled: false,
        refused: false,
        tail: "all passed".to_string(),
    }
}

fn fail(tail: &str) -> TestOutcome {
    TestOutcome {
        passed: false,
        stalled: false,
        refused: false,
        tail: tail.to_string(),
    }
}

fn stall() -> TestOutcome {
    TestOutcome {
        passed: false,
        stalled: true,
        refused: false,
        tail: String::new(),
    }
}

/// The runner would not start the tests: `tail` is its refusal text.
fn refusal(tail: &str) -> TestOutcome {
    TestOutcome {
        passed: false,
        stalled: false,
        refused: true,
        tail: tail.to_string(),
    }
}

impl TestRunner for FakeTests {
    fn ids(&self, folder: &Path) -> std::io::Result<Ids> {
        match self.ids {
            Some(ids) => ids(folder),
            None => folder_ids(folder),
        }
    }

    fn run(&self, folder: &Path, _spec: &TestSpec, _stall: Duration) -> TestOutcome {
        self.calls.fetch_add(1, Ordering::SeqCst);
        // What this run leaves in the folder (a build file nobody ignored, a rewritten lock).
        let left = self.leaves.lock().unwrap().pop_front().unwrap_or_default();
        for (rel, text) in left {
            write(&folder.join(rel), &text);
        }
        let outcome = self
            .answers
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(pass);
        if let Some(flag) = &self.flag_after {
            flag.store(true, Ordering::SeqCst);
        }
        outcome
    }

    fn run_cancellable(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        cancel: &AtomicBool,
    ) -> TestOutcome {
        if !self.blocks {
            return self.run(folder, spec, stall);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        while !cancel.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.stopped.fetch_add(1, Ordering::SeqCst);
        fail("stopped")
    }
}

struct Fx {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    side: tempfile::TempDir,
    env: Env,
    key: Secret,
    cfg: HelperConfig,
    spec: PathBuf,
    /// The `docker` the run is given: one that does not exist, unless a test swaps it.
    docker: PathBuf,
    /// The cancel flag the run is given: none, unless a test sets one.
    cancel: Option<Arc<AtomicBool>>,
    /// The clock the run is given, in epoch seconds.
    now: i64,
}

fn connection(id: &str) -> Connection {
    Connection {
        id: id.to_string(),
        label: id.to_string(),
        enabled: true,
    }
}

fn go_role(model: &str) -> RoleSpec {
    RoleSpec {
        endpoint: Endpoint::Go,
        engine: EngineKind::ClaudeCode,
        model: model.to_string(),
    }
}

/// A repo with `src/lib.rs`, `tests/t.rs` and `README.md`; a home with a key file; a config with
/// two connections, a Go `bulk` role and a Go `harder` role; and a spec.
fn fx() -> Fx {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let side = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    git(repo.path(), &["config", "user.email", "dev@example.test"]);
    git(repo.path(), &["config", "user.name", "Dev"]);
    write(&repo.path().join("src/lib.rs"), "one\n");
    write(&repo.path().join("tests/t.rs"), "t\n");
    write(&repo.path().join("README.md"), "readme\n");
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-q", "-m", "first"]);

    let key_dir = home.path().join(".config/anthology-helper");
    std::fs::create_dir_all(&key_dir).unwrap();
    std::fs::set_permissions(&key_dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let key_file = key_dir.join("k.env");
    std::fs::write(&key_file, format!("OPENCODE_API_KEY={KEY_VALUE}\n")).unwrap();
    std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600)).unwrap();

    let env = Env::default()
        .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
        .with_os("HOME", home.path());
    let key = keyfile::read_key(&env, "k.env", "OPENCODE_API_KEY").expect("the key reads");

    let mut cfg = defaults(
        "k.env",
        "OPENCODE_API_KEY",
        vec![connection("conn-a"), connection("conn-b")],
        true,
    );
    cfg.roles.insert(Role::Harder, go_role("glm-5.3"));
    cfg.stall_secs = 1;
    cfg.start_secs = 1;

    let spec = side.path().join("spec.md");
    std::fs::write(&spec, "# Add the parser\n\nWrite it in src/lib.rs.\n").unwrap();
    Fx {
        repo,
        home,
        side,
        env,
        key,
        cfg,
        spec,
        docker: PathBuf::from("/nonexistent/bin/docker"),
        cancel: None,
        now: NOW,
    }
}

impl Fx {
    fn args(&self) -> JobArgs {
        JobArgs {
            mode: Mode::Write,
            role: Role::Default,
            plan_out: false,
            spec: self.spec.clone(),
            scope: parse_scope(&["src".to_string()]).unwrap(),
            mcp_servers: Vec::new(),
            mcp_tools: Vec::new(),
            skills: Vec::new(),
            test: Some(TestSpec {
                command: "cargo test".to_string(),
                image: "rust:1".to_string(),
            }),
            writes_tests: false,
            urgent: false,
            folder: None,
            base: "main".to_string(),
            inputs: Vec::new(),
        }
    }

    fn read_args(&self) -> JobArgs {
        JobArgs {
            mode: Mode::Read,
            folder: Some(self.repo.path().to_path_buf()),
            test: None,
            ..self.args()
        }
    }

    fn run(&self, args: &JobArgs, engine: &ScriptEngine, tests: &FakeTests) -> JobResult {
        self.run_at(args, engine, tests, &self.unreachable_endpoints())
    }

    fn run_at(
        &self,
        args: &JobArgs,
        engine: &ScriptEngine,
        tests: &FakeTests,
        http: &Endpoints,
    ) -> JobResult {
        let now = || self.now;
        let deps = Deps {
            env: &self.env,
            engine,
            tests,
            http,
            now: &now,
            key: &self.key,
            docker: &self.docker,
            cancel: self.cancel.clone(),
        };
        run_job(&self.cfg, args, self.repo.path(), &deps)
    }

    /// Both URLs refuse the connection at once, so no test reaches a real service.
    fn unreachable_endpoints(&self) -> Endpoints {
        Endpoints {
            console: "http://127.0.0.1:9/inference/anthropic".to_string(),
            go_usage: "http://127.0.0.1:9/inference/go/v1/usage".to_string(),
            ..Endpoints::default()
        }
    }

    fn helper_dir(&self) -> PathBuf {
        self.home.path().join(".claude/anthology/helper")
    }

    fn helper_branches(&self) -> Vec<String> {
        git(self.repo.path(), &["branch", "--list", "helper/*"])
            .lines()
            .map(|l| l.trim_start_matches(['*', '+', ' ']).to_string())
            .collect()
    }

    fn helper_worktrees(&self) -> usize {
        git(self.repo.path(), &["worktree", "list"])
            .lines()
            .filter(|l| l.contains("helper-"))
            .count()
    }

    fn files_in(&self, dir: &str) -> Vec<String> {
        match std::fs::read_dir(self.helper_dir().join(dir)) {
            Ok(rd) => rd
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect(),
            Err(_) => Vec::new(),
        }
    }
}

fn reason(r: &JobResult) -> &str {
    r.reason.as_deref().unwrap_or("")
}

#[test]
fn a_clean_write_job_commits_and_reports_done() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);

    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.reason, None);
    assert_eq!(exit_code(r.status), 0);
    assert_eq!(r.engine, "claude-code");
    assert_eq!(r.role, Role::Default);
    assert_eq!(r.endpoint, Some(Endpoint::Console));
    assert_eq!(r.model.as_deref(), Some("claude-haiku-5-5"));
    assert_eq!(r.connection.as_deref(), Some("conn-a"));
    assert_eq!(r.mode, Mode::Write);
    assert_eq!(r.tests, "passed");
    assert_eq!(r.attempts, 1);
    assert_eq!(r.changed_lines, Some(2));
    assert_eq!(r.cost_basis, "list");
    let cost = r.cost_usd.expect("a cost on a Console run");
    assert!((cost - 3.5e-6).abs() < 1e-12, "{cost}");
    assert!(r.tokens.output > 0);
    assert_eq!(engine.starts(), 1);
    assert_eq!(tests.calls(), 1);

    let worktree = r.worktree.clone().expect("a worktree");
    let branch = r.branch.clone().expect("a branch");
    let commit = r.commit.clone().expect("a commit");
    assert!(branch.starts_with("helper/"));
    assert_eq!(git(&worktree, &["rev-parse", "HEAD"]).trim(), commit);
    assert_eq!(
        git(&worktree, &["log", "-1", "--format=%s"]).trim(),
        "Add the parser"
    );
    assert_eq!(
        std::fs::read_to_string(worktree.join("src/lib.rs")).unwrap(),
        "two\n"
    );
    // The log is the engine's file; the scripted engine writes none.
    let log = r.log.clone().expect("a log path");
    assert_eq!(log, engine.jobs()[0].log);
    assert!(log.starts_with(fx.helper_dir().join("runs")));

    // The record and the spend carry the run.
    let entries = record::load(&fx.env);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].outcome, Outcome::FirstRun);
    assert_eq!(entries[0].status, "done");
    assert_eq!(entries[0].connection.as_deref(), Some("conn-a"));
    let totals = spend::totals(&fx.env);
    assert_eq!(totals.len(), 1);
    assert_eq!(
        (totals[0].0.as_str(), totals[0].1.as_str()),
        ("conn-a", "2026-12")
    );
}

#[test]
fn the_fallback_role_needs_plan_out() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-sonnet-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default();
    let args = JobArgs {
        role: Role::Fallback,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &tests);
    assert_eq!(r.status, Status::Unavailable);
    assert_eq!(reason(&r), "the fallback role needs --plan-out");
    assert_eq!(exit_code(r.status), 4);
    assert_eq!(engine.starts(), 0);

    let allowed = JobArgs {
        plan_out: true,
        ..args
    };
    let r = fx.run(&allowed, &engine, &tests);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.model.as_deref(), Some("claude-sonnet-5-5"));
}

#[test]
fn a_go_claude_role_is_refused_before_any_start() {
    let mut fx = fx();
    fx.cfg.roles.insert(Role::Bulk, go_role("claude-haiku-5-5"));
    let engine = ScriptEngine::new(vec![ok("claude-haiku-5-5")]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable);
    assert!(
        reason(&r).contains("never runs a Claude model"),
        "{}",
        reason(&r)
    );
    assert_eq!(engine.starts(), 0);
    assert!(fx.helper_branches().is_empty());
}

#[test]
fn a_role_that_is_not_configured_is_unavailable() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Harder);
    let engine = ScriptEngine::new(vec![ok("glm-5.3")]);
    let args = JobArgs {
        role: Role::Harder,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable);
    assert!(reason(&r).contains("harder"), "{}", reason(&r));
    assert_eq!(engine.starts(), 0);
}

#[test]
fn a_dead_first_connection_moves_to_the_second_and_is_marked() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());

    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.connection.as_deref(), Some("conn-b"));
    assert_eq!(r.attempts, 2);
    assert_eq!(engine.starts(), 2);
    let marks = status::failed(&fx.env);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks["conn-a"].0, "access");
    assert_eq!(marks["conn-a"].1, NOW);
    // The first attempt's worktree and branch are gone; the second one stays.
    assert_eq!(fx.helper_branches(), vec![r.branch.clone().unwrap()]);
    assert_eq!(fx.helper_worktrees(), 1);
    // Both attempts used the model of their own connection.
    let ids: Vec<String> = engine.jobs().iter().map(|j| j.model_id.clone()).collect();
    assert_eq!(ids, ["conn-a/claude-haiku-5-5", "conn-b/claude-haiku-5-5"]);
}

#[test]
fn a_marked_connection_is_skipped_next_time() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        failure("credit-low", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let first = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(first.status, Status::Done, "{:?}", first.reason);
    assert_eq!(status::failed(&fx.env)["conn-a"].0, "credit");

    let again = ScriptEngine::new(vec![
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "three\n"),
    ]);
    let second = fx.run(&fx.args(), &again, &FakeTests::default());
    assert_eq!(second.status, Status::Done, "{:?}", second.reason);
    assert_eq!(again.starts(), 1);
    assert_eq!(again.jobs()[0].model_id, "conn-b/claude-haiku-5-5");
    assert_ne!(first.branch, second.branch);
}

#[test]
fn all_connections_dead_falls_to_bulk_once() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        failure("auth-401", "conn-b/claude-haiku-5-5"),
        ok("glm-5.3-flash").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());

    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.endpoint, Some(Endpoint::Go));
    assert_eq!(r.model.as_deref(), Some("glm-5.3-flash"));
    assert_eq!(r.connection, None);
    assert_eq!(r.cost_basis, "go-tokens");
    // The Claude Code figure means nothing for a Go model: it is ignored.
    assert_eq!(r.cost_usd, None);
    assert_eq!(engine.starts(), 3);
    assert_eq!(engine.jobs()[2].model_id, "glm-5.3-flash");
    assert_eq!(status::failed(&fx.env).len(), 2);
    assert!(spend::totals(&fx.env).is_empty());
}

#[test]
fn a_go_run_books_no_cost_whatever_its_result_says() {
    let fx = fx();
    let lines: Vec<String> = lines_for("ok", "glm-5.3-flash")
        .into_iter()
        .map(|l| {
            l.replace(
                "\"total_cost_usd\":0.0000035000000000000004",
                "\"total_cost_usd\":9.87",
            )
        })
        .collect();
    assert!(
        lines.iter().any(|l| l.contains("9.87")),
        "the fixture changed"
    );
    let engine = ScriptEngine::new(vec![
        Script::new(FakeEngine::from_lines(&lines)).writing("src/lib.rs", "two\n"),
    ]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.cost_basis, "go-tokens");
    assert_eq!(r.cost_usd, None);
    assert!(!r.to_json().contains("9.87"));
    // Tokens are counted, and nothing is booked in the spend store or the record.
    assert!(r.tokens.output > 0);
    assert!(spend::totals(&fx.env).is_empty());
    assert_eq!(record::load(&fx.env)[0].cost_usd, None);
}

#[test]
fn a_dead_bulk_ends_the_chain_as_unavailable() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        failure("access-403", "conn-b/claude-haiku-5-5"),
        hangs_before_working("glm-5.3-flash"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 3);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn all_dead_and_no_bulk_is_quota_credit() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    let engine = ScriptEngine::new(vec![
        failure("credit-low", "conn-a/claude-haiku-5-5"),
        failure("credit-low", "conn-b/claude-haiku-5-5"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Quota);
    assert_eq!(reason(&r), "credit");
    assert_eq!(r.resets_at, None);
    assert_eq!(r.commit, None);
    assert_eq!(exit_code(r.status), 3);
    assert_eq!(engine.starts(), 2);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn refused_keys_end_unavailable_not_quota() {
    // A Console 403 and a Console 401 on every connection, and no bulk role.
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        failure("auth-401", "conn-b/claude-haiku-5-5"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(exit_code(r.status), 4);
    assert_eq!(engine.starts(), 2);

    // One refused connection among dead ones still needs the user: unavailable.
    let fx = {
        let mut fx = self::fx();
        fx.cfg.roles.remove(&Role::Bulk);
        fx
    };
    let engine = ScriptEngine::new(vec![
        failure("credit-low", "conn-a/claude-haiku-5-5"),
        failure("auth-401", "conn-b/claude-haiku-5-5"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
}

#[test]
fn a_go_401_ends_unavailable() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![failure("auth-401", "glm-5.3-flash")]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 1);
}

#[test]
fn the_earliest_quota_reset_is_reported() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    let at = quota_naming;
    // The first connection frees up first; the one seen last frees up later.
    let engine = ScriptEngine::new(vec![
        at("conn-a/claude-haiku-5-5", "2026-12-05T20:00:00Z"),
        at("conn-b/claude-haiku-5-5", "2026-12-06T03:00:00Z"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(r.resets_at.as_deref(), Some("2026-12-05T20:00:00Z"));

    // Zones count: 03:00 at +05:00 is 22:00 UTC the day before, earlier than 23:00Z. The worker
    // text's time is read as UTC.
    let mut fx = self::fx();
    fx.cfg.roles.remove(&Role::Bulk);
    let engine = ScriptEngine::new(vec![
        at("conn-a/claude-haiku-5-5", "2026-12-05T23:00:00Z"),
        at("conn-b/claude-haiku-5-5", "2026-12-06T03:00:00+05:00"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.resets_at.as_deref(), Some("2026-12-05T22:00:00Z"));
}

#[test]
fn one_model_on_one_route_is_tried_once() {
    // `default` on Go with the same Go model as `bulk`: the chain holds it once.
    let mut fx = fx();
    fx.cfg.roles.insert(Role::Default, go_role("glm-5.3-flash"));
    let engine = ScriptEngine::new(vec![hangs_before_working("glm-5.3-flash")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 1);
}

#[test]
fn every_enabled_connection_marked_is_unavailable_and_names_them_without_a_start() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    status::mark_failed(&fx.env, "conn-a", "credit", NOW).unwrap();
    status::mark_failed(&fx.env, "conn-b", "auth", NOW).unwrap();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(exit_code(r.status), 4);
    assert_eq!(
        reason(&r),
        "all connections marked failed: conn-a, conn-b; run anthology helper connections check"
    );
    assert_eq!(r.resets_at, None);
    assert_eq!(engine.starts(), 0);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn a_disabled_connection_is_not_named_when_the_enabled_ones_are_marked() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    fx.cfg.connections[1].enabled = false;
    status::mark_failed(&fx.env, "conn-a", "credit", NOW).unwrap();
    status::mark_failed(&fx.env, "conn-b", "credit", NOW).unwrap();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(
        reason(&r),
        "all connections marked failed: conn-a; run anthology helper connections check"
    );
}

#[test]
fn a_quota_mark_whose_reset_time_has_passed_clears_and_the_connection_runs() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    status::mark_failed_until(&fx.env, "conn-a", "quota", NOW - 3600, Some(NOW - 10)).unwrap();
    status::mark_failed_until(&fx.env, "conn-b", "quota", NOW - 3600, Some(NOW - 1)).unwrap();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(engine.jobs()[0].model_id, "conn-a/claude-haiku-5-5");
    // The mark is gone from the file, not only ignored.
    assert!(status::failed(&fx.env).is_empty());
}

#[test]
fn a_quota_mark_still_in_force_and_a_mark_with_no_reset_time_are_kept() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    status::mark_failed_until(&fx.env, "conn-a", "quota", NOW - 3600, Some(NOW + 60)).unwrap();
    status::mark_failed_until(&fx.env, "conn-b", "quota", NOW - 3600, None).unwrap();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert!(reason(&r).starts_with("all connections marked failed: conn-a, conn-b;"));
    assert_eq!(engine.starts(), 0);
    assert_eq!(status::failed(&fx.env).len(), 2);
}

#[test]
fn a_credit_mark_never_expires_whatever_the_clock_says() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    status::mark_failed(&fx.env, "conn-a", "credit", 1).unwrap();
    status::mark_failed(&fx.env, "conn-b", "credit", 1).unwrap();
    fx.now = NOW * 2;
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 0);
}

#[test]
fn a_console_quota_that_names_a_reset_time_marks_the_connection_until_then() {
    let mut fx = fx();
    fx.cfg.roles.remove(&Role::Bulk);
    let engine = ScriptEngine::new(vec![
        quota_naming("conn-a/claude-haiku-5-5", QUOTA_RESET),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(status::failed(&fx.env)["conn-a"].0, "quota");

    // Before the reset time the mark holds; after it, the connection is tried again.
    let before = ScriptEngine::new(vec![
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "three\n"),
    ]);
    fx.now = NOW + 3600;
    assert_eq!(
        fx.run(&fx.args(), &before, &FakeTests::default()).status,
        Status::Done
    );
    assert_eq!(before.jobs()[0].model_id, "conn-b/claude-haiku-5-5");

    let after = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "four\n"),
    ]);
    // 2026-12-05T18:00:00Z is eight hours after NOW.
    fx.now = NOW + 8 * 3600;
    let r = fx.run(&fx.args(), &after, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(after.jobs()[0].model_id, "conn-a/claude-haiku-5-5");
    assert!(!status::failed(&fx.env).contains_key("conn-a"));
}

#[test]
fn a_go_quota_returns_resets_at() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![quota_naming("glm-5.3-flash", QUOTA_RESET)]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(r.resets_at.as_deref(), Some(QUOTA_RESET));
    assert_eq!(r.endpoint, Some(Endpoint::Go));
    assert_eq!(r.cost_basis, "go-tokens");
    assert_eq!(engine.starts(), 1);
    assert!(status::failed(&fx.env).is_empty());
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn a_console_quota_marks_the_connection_and_tries_the_next() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        failure("quota-429", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(status::failed(&fx.env)["conn-a"].0, "quota");
}

/// The `on_quota` member of a result's JSON: `None` when the key is missing.
fn on_quota_member(r: &JobResult) -> Option<json::Value> {
    json::loads(&r.to_json())
        .unwrap()
        .as_object()
        .unwrap()
        .get("on_quota")
        .cloned()
}

/// The text of `on_quota`; `None` when the key is missing or null.
fn on_quota_of(r: &JobResult) -> Option<String> {
    on_quota_member(r).and_then(|v| v.as_str().map(str::to_string))
}

/// Every Console connection runs out of quota, with no bulk role.
fn console_quota(fx: &mut Fx, args: &JobArgs) -> JobResult {
    fx.cfg.roles.remove(&Role::Bulk);
    let engine = ScriptEngine::new(vec![
        failure("quota-429", "conn-a/claude-haiku-5-5"),
        failure("quota-429", "conn-b/claude-haiku-5-5"),
    ]);
    fx.run(args, &engine, &FakeTests::default())
}

#[test]
fn a_quota_result_carries_the_on_quota_choice_of_the_config() {
    let mut fx = fx();
    let args = fx.args();
    let r = console_quota(&mut fx, &args);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(on_quota_of(&r), Some("wait".to_string()));

    let mut fx = self::fx();
    fx.cfg.quota = QuotaBehavior::SonnetNow;
    let args = fx.args();
    let r = console_quota(&mut fx, &args);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(on_quota_of(&r), Some("sonnet".to_string()));
}

#[test]
fn urgent_forces_sonnet_on_a_quota_whatever_the_config_says() {
    let mut fx = fx();
    assert_eq!(fx.cfg.quota, QuotaBehavior::Wait);
    let args = JobArgs {
        urgent: true,
        ..fx.args()
    };
    let r = console_quota(&mut fx, &args);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(on_quota_of(&r), Some("sonnet".to_string()));
}

#[test]
fn a_go_quota_carries_on_quota_and_other_results_carry_null() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![quota_naming("glm-5.3-flash", QUOTA_RESET)]);
    let args = JobArgs {
        role: Role::Bulk,
        urgent: true,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(on_quota_of(&r), Some("sonnet".to_string()));

    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let done = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(done.status, Status::Done, "{:?}", done.reason);
    assert!(on_quota_member(&done).is_some_and(|v| v.is_null()));
}

#[test]
fn a_harder_job_never_falls_to_bulk() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![hangs_before_working("glm-5.3")]);
    let args = JobArgs {
        role: Role::Harder,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 1);
    assert_eq!(engine.jobs()[0].model_id, "glm-5.3");
    assert!(status::failed(&fx.env).is_empty());
}

#[test]
fn a_worker_that_is_not_ours_is_unavailable_with_no_failover() {
    let fx = fx();
    let lines: Vec<String> = lines_for("ok", "conn-a/claude-haiku-5-5")
        .into_iter()
        .map(|l| {
            if l.contains("\"subtype\":\"init\"") {
                l.replace("apiKeyHelper", "claude.ai")
            } else {
                l
            }
        })
        .collect();
    assert!(
        lines.iter().any(|l| l.contains("claude.ai")),
        "the fixture changed"
    );
    let engine = ScriptEngine::new(vec![Script::new(FakeEngine::from_lines(&lines))]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable);
    assert!(
        reason(&r).contains("apiKeySource claude.ai"),
        "{}",
        reason(&r)
    );
    assert_eq!(engine.starts(), 1);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn failing_tests_get_one_retry_then_fail_without_a_commit() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![fail("first-failure"), fail("second-failure")]);
    let r = fx.run(&fx.args(), &engine, &tests);

    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(exit_code(r.status), 1);
    assert_eq!(r.tests, "failed");
    assert_eq!(r.attempts, 2);
    assert_eq!(r.commit, None);
    assert_eq!(engine.starts(), 2);
    assert_eq!(tests.calls(), 2);
    // The retry brief carries the failure text.
    let jobs = engine.jobs();
    assert!(!jobs[0].brief.contains("first-failure"));
    assert!(
        jobs[1].brief.contains(
            "The test command failed. Its output ends with:\nfirst-failure\nFix the code"
        )
    );
    // Both runs used the same folder, and no commit and no branch was left.
    assert_eq!(jobs[0].folder, jobs[1].folder);
    assert_eq!(
        git(fx.repo.path(), &["rev-list", "--all", "--count"]).trim(),
        "1"
    );
    assert!(fx.helper_branches().is_empty());
    assert_eq!(record::load(&fx.env)[0].outcome, Outcome::Failed);
}

#[test]
fn a_failing_test_run_does_not_move_down_the_chain() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![fail("boom"), pass()]);
    let r = fx.run(&fx.args(), &engine, &tests);

    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.tests, "passed");
    assert_eq!(engine.starts(), 2);
    let ids: Vec<String> = engine.jobs().iter().map(|j| j.model_id.clone()).collect();
    assert_eq!(ids, ["conn-a/claude-haiku-5-5", "conn-a/claude-haiku-5-5"]);
    assert!(status::failed(&fx.env).is_empty());
    assert_eq!(record::load(&fx.env)[0].outcome, Outcome::AfterRetry);
}

#[test]
fn a_stalled_test_run_fails_without_a_retry() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![stall()]);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert_eq!(reason(&r), "test stalled");
    assert_eq!(r.tests, "stalled");
    assert_eq!(engine.starts(), 1);
}

#[test]
fn a_refused_test_run_fails_at_once_with_the_refusal_as_the_reason_and_no_retry() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![refusal(
        "refused: the job folder belongs to the root group",
    )]);
    let r = fx.run(&fx.args(), &engine, &tests);

    assert_eq!(r.status, Status::Failed);
    assert_eq!(exit_code(r.status), 1);
    assert_eq!(
        reason(&r),
        "test run refused: the job folder belongs to the root group"
    );
    // No test ran, so no test failed; and the worker is not asked again.
    assert_eq!(r.tests, "not-run");
    assert_eq!(tests.calls(), 1);
    assert_eq!(engine.starts(), 1);
    assert_eq!(r.commit, None);
    assert_eq!(
        git(fx.repo.path(), &["rev-list", "--all", "--count"]).trim(),
        "1"
    );
    assert!(fx.helper_branches().is_empty());
    assert_eq!(record::load(&fx.env)[0].outcome, Outcome::Failed);
}

#[test]
fn a_run_that_could_not_start_says_so_and_is_not_retried() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![refusal("could not start docker: no such file")]);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert_eq!(
        reason(&r),
        "test run could not start: could not start docker: no such file"
    );
    assert_eq!(r.tests, "not-run");
    assert_eq!(tests.calls(), 1);
    assert_eq!(engine.starts(), 1);
}

#[test]
fn the_workers_run_tests_wrapper_uses_the_users_group_for_a_root_group_folder() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default().with_ids(root_group_folder);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    let wrappers = engine.wrappers.lock().unwrap().clone();
    assert_eq!(wrappers.len(), 1);
    assert!(wrappers[0].contains("--user 1000:20 "), "{}", wrappers[0]);
    assert!(!wrappers[0].contains("--user 1000:0 "), "{}", wrappers[0]);
}

#[test]
fn a_root_group_folder_and_user_refuse_the_job_before_any_worker_starts() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default().with_ids(root_group_user);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Unavailable);
    assert_eq!(
        reason(&r),
        "test run refused: the job folder belongs to the root group"
    );
    // No paid run, no test run, nothing left behind.
    assert_eq!(engine.starts(), 0);
    assert_eq!(tests.calls(), 0);
    assert_eq!(fx.helper_worktrees(), 0);
    assert!(fx.helper_branches().is_empty());
}

/// A job folder owned by root, in an ordinary group.
fn root_owned_folder(_: &Path) -> std::io::Result<Ids> {
    Ok(Ids {
        uid: 0,
        gid: 1000,
        user_gid: 20,
    })
}

#[test]
fn a_root_owned_folder_refuses_the_job_before_any_worker_starts() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default().with_ids(root_owned_folder);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Unavailable);
    assert_eq!(
        reason(&r),
        "test run refused: the job folder belongs to root"
    );
    assert_eq!(engine.starts(), 0);
    assert_eq!(tests.calls(), 0);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn what_a_test_run_leaves_behind_is_not_judged_or_committed_on_the_retry() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    // The first (failing) test run leaves a file nobody ignored, outside the scope, and rewrites
    // a tracked file outside the scope.
    let tests = FakeTests::new(vec![fail("again"), pass()]).leaving(vec![vec![
        ("build-output.txt", "junk\n"),
        ("README.md", "rewritten by the tests\n"),
    ]]);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(engine.starts(), 2);
    let worktree = r.worktree.clone().unwrap();
    let files = git(&worktree, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "src/lib.rs");
}

#[test]
fn a_file_the_worker_adds_on_the_retry_is_still_judged() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
        ok("conn-a/claude-haiku-5-5").writing("scratch.txt", "oops\n"),
    ]);
    let tests = FakeTests::new(vec![fail("again"), pass()])
        .leaving(vec![vec![("build-output.txt", "junk\n")]]);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("scratch.txt"), "{}", reason(&r));
    assert!(!reason(&r).contains("build-output.txt"), "{}", reason(&r));
}

#[test]
fn a_stall_is_failed_with_a_log_path() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![stalls_while_working("conn-a/claude-haiku-5-5")]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("silent"), "{}", reason(&r));
    assert!(r.log.as_ref().is_some_and(|l| l.ends_with("log.jsonl")));
    assert_eq!(engine.starts(), 1);
    assert_eq!(tests.calls(), 0);
    assert_eq!(r.tests, "not-run");
    assert_eq!(r.worktree, None);
    assert_eq!(fx.helper_worktrees(), 0);
    assert!(status::failed(&fx.env).is_empty());
}

#[test]
fn an_out_of_scope_change_or_stray_file_fails() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5")
            .writing("src/lib.rs", "two\n")
            .writing("README.md", "changed\n")
            .writing("notes.txt", "scratch\n"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("README.md"), "{}", reason(&r));
    assert!(reason(&r).contains("notes.txt"), "{}", reason(&r));
    assert_eq!(r.tests, "not-run");
    assert_eq!(tests.calls(), 0);
    assert_eq!(r.commit, None);
    assert_eq!(
        git(fx.repo.path(), &["rev-list", "--all", "--count"]).trim(),
        "1"
    );
}

#[test]
fn a_test_edit_fails_unless_writes_tests() {
    let fx = fx();
    let scope = parse_scope(&["src".to_string(), "tests".to_string()]).unwrap();
    let script = ok("conn-a/claude-haiku-5-5")
        .writing("src/lib.rs", "two\n")
        .writing("tests/t.rs", "edited\n");
    let args = JobArgs {
        scope: scope.clone(),
        ..fx.args()
    };
    let engine = ScriptEngine::new(vec![script.clone()]);
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("test file"), "{}", reason(&r));
    assert!(reason(&r).contains("tests/t.rs"), "{}", reason(&r));

    let writes = JobArgs {
        scope,
        writes_tests: true,
        ..fx.args()
    };
    let engine = ScriptEngine::new(vec![script]);
    let r = fx.run(&writes, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
}

#[test]
fn a_job_that_changes_nothing_fails() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("no changes"), "{}", reason(&r));
    assert_eq!(tests.calls(), 0);
}

#[test]
fn a_git_status_that_fails_is_a_refusal_not_no_changes() {
    let fx = fx();
    let mut script = ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n");
    script.break_git = true;
    let engine = ScriptEngine::new(vec![script]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("git status"), "{}", reason(&r));
    assert_eq!(r.commit, None);
    assert_eq!(tests.calls(), 0);
}

#[test]
fn a_failed_discard_is_reported_and_the_run_goes_on() {
    let fx = fx();
    let mut first = failure("access-403", "conn-a/claude-haiku-5-5");
    first.detach_worktree = true;
    let engine = ScriptEngine::new(vec![
        first,
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.connection.as_deref(), Some("conn-b"));
    let left = engine.jobs()[0].folder.clone();
    assert!(left.exists());
    assert!(reason(&r).contains("left behind"), "{}", reason(&r));
    assert!(
        reason(&r).contains(&left.to_string_lossy().into_owned()),
        "{}",
        reason(&r)
    );
    // The log notes it.
    let log = std::fs::read_to_string(r.log.as_ref().unwrap()).unwrap();
    assert!(log.contains("discard"), "{log}");
}

#[test]
fn a_read_job_writes_the_answer_to_out() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let tests = FakeTests::default();
    let mut args = fx.read_args();
    args.scope = parse_scope(&["src".to_string()]).unwrap();
    let r = fx.run(&args, &engine, &tests);

    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.mode, Mode::Read);
    assert_eq!(r.tests, "not-run");
    assert_eq!(r.worktree, None);
    assert_eq!(r.branch, None);
    assert_eq!(r.commit, None);
    assert_eq!(r.changed_lines, None);
    // The answer has one place, named by the run: <ah>/helper/out/<run_id>.md.
    let out = r.out.clone().expect("an out path");
    let run_id = r
        .log
        .as_ref()
        .unwrap()
        .parent()
        .unwrap()
        .file_name()
        .unwrap();
    assert_eq!(
        out,
        fx.helper_dir()
            .join("out")
            .join(format!("{}.md", run_id.to_string_lossy()))
    );
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "ok");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&out), 0o600);
    assert_eq!(mode(out.parent().unwrap()), 0o700);
    assert_eq!(fx.files_in("out").len(), 1);
    assert!(
        json::loads(&r.to_json())
            .unwrap()
            .as_object()
            .unwrap()
            .get("out")
            .and_then(|v| v.as_str().map(str::to_string))
            .is_some_and(|s| s == out.to_string_lossy()),
        "the result's out field names the file"
    );
    assert_eq!(tests.calls(), 0);
    assert_eq!(fx.helper_worktrees(), 0);
    // The worker works in the folder it was given, with read tools only.
    let job = &engine.jobs()[0];
    assert_eq!(job.folder, std::fs::canonicalize(fx.repo.path()).unwrap());
    assert!(
        job.brief
            .contains("You have read and search tools only. Cite every claim as path:line.")
    );
    assert!(
        job.filter
            .allowed_tools
            .iter()
            .all(|t| !t.starts_with("Edit") && !t.starts_with("Write"))
    );
    assert!(job.filter.disallowed_tools.contains(&"Bash".to_string()));
}

#[test]
fn a_write_job_has_no_out_path() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.out, None);
    assert!(fx.files_in("out").is_empty());
}

#[test]
fn an_empty_read_answer_is_a_failure() {
    let fx = fx();
    let mut lines = lines_for("ok", "conn-a/claude-haiku-5-5");
    let last = lines.len() - 1;
    lines[last] = lines[last].replace("\"result\":\"ok\"", "\"result\":\"\"");
    assert!(
        lines[last].contains("\"result\":\"\""),
        "the fixture changed"
    );
    let engine = ScriptEngine::new(vec![Script::new(FakeEngine::from_lines(&lines))]);
    let r = fx.run(&fx.read_args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("empty"), "{}", reason(&r));
    assert_eq!(r.out, None);
    assert!(fx.files_in("out").is_empty());
}

#[test]
fn a_read_scope_over_the_limit_is_refused() {
    let mut fx = fx();
    fx.cfg.read_limit_bytes = 100;
    write(&fx.repo.path().join("src/big.txt"), &"x".repeat(500));
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.read_args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable);
    assert_eq!(
        reason(&r),
        "scope is over the read limit (100 bytes); split the job"
    );
    assert_eq!(engine.starts(), 0);
}

#[test]
fn huge_seeded_spend_and_full_go_windows_stop_nothing() {
    let fx = fx();
    spend::add(&fx.env, "conn-a", "2026-12", 1e9).unwrap();
    let server = TestServer::http();
    server.route(
        "/usage",
        Route::ok(
            br#"{"usage":{"monthly":{"percent":99,"resetsAt":"2026-12-31T00:00:00Z","status":"ok"},"rolling":{"percent":99,"resetsAt":"2026-12-05T15:00:00Z","status":"ok"},"weekly":{"percent":99,"resetsAt":"2026-12-07T00:00:00Z","status":"ok"}}}"#,
        ),
    );
    let http = Endpoints {
        console: server.url("/inference/anthropic"),
        go_usage: server.url("/usage"),
        ..Endpoints::default()
    };

    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run_at(&fx.args(), &engine, &FakeTests::default(), &http);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);

    let engine = ScriptEngine::new(vec![ok("glm-5.3-flash").writing("src/lib.rs", "three\n")]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    let r = fx.run_at(&args, &engine, &FakeTests::default(), &http);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(r.cost_basis, "go-tokens");

    // The Go run left one usage snapshot, and the console run's spend was added to the seed.
    let snapshots = std::fs::read_to_string(fx.helper_dir().join("go-usage.jsonl")).unwrap();
    assert_eq!(snapshots.lines().count(), 1, "{snapshots}");
    let line = json::loads(snapshots.lines().next().unwrap()).unwrap();
    let line = line.as_object().unwrap();
    assert_eq!(line.get("monthly_pct").and_then(|v| v.as_i64()), Some(99));
    assert_eq!(
        line.get("model").and_then(|v| v.as_str()),
        Some("glm-5.3-flash")
    );
    let seeded = spend::totals(&fx.env);
    assert_eq!(seeded.len(), 1);
    assert!(seeded[0].2 > 1e9);
}

#[test]
fn two_jobs_get_distinct_runs() {
    let fx = fx();
    let one = |fx: &Fx| {
        let engine = ScriptEngine::new(vec![
            ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
        ]);
        let r = fx.run(&fx.args(), &engine, &FakeTests::default());
        (r, engine.jobs()[0].key_helper.clone())
    };
    let ((a, key_a), (b, key_b)) = std::thread::scope(|s| {
        let ta = s.spawn(|| one(&fx));
        let tb = s.spawn(|| one(&fx));
        (ta.join().unwrap(), tb.join().unwrap())
    });
    assert_eq!(a.status, Status::Done, "{:?}", a.reason);
    assert_eq!(b.status, Status::Done, "{:?}", b.reason);
    assert_ne!(a.worktree, b.worktree);
    assert_ne!(a.branch, b.branch);
    assert_ne!(key_a, key_b);
    assert_ne!(a.log, b.log);
    assert_eq!(record::load(&fx.env).len(), 2);
}

#[test]
fn the_result_is_one_json_line_with_the_keys_in_order() {
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    let text = r.to_json();
    assert!(!text.contains('\n'), "{text}");
    let doc = json::loads(&text).unwrap();
    let keys: Vec<&str> = doc.as_object().unwrap().iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        [
            "status",
            "reason",
            "engine",
            "role",
            "endpoint",
            "model",
            "connection",
            "mode",
            "worktree",
            "branch",
            "commit",
            "out",
            "tests",
            "changed_lines",
            "attempts",
            "tokens",
            "cost_usd",
            "cost_basis",
            "resets_at",
            "on_quota",
            "log",
            "secs"
        ]
    );
    let obj = doc.as_object().unwrap();
    assert_eq!(obj.get("status").and_then(|v| v.as_str()), Some("done"));
    assert_eq!(obj.get("reason").map(|v| v.is_null()), Some(true));
    assert_eq!(
        obj.get("endpoint").and_then(|v| v.as_str()),
        Some("console")
    );
    assert_eq!(obj.get("attempts").and_then(|v| v.as_i64()), Some(1));
    let tokens: Vec<&str> = obj
        .get("tokens")
        .and_then(|v| v.as_object())
        .unwrap()
        .iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(tokens, ["input", "cache_read", "cache_write", "output"]);
    // No key value, ever.
    assert!(!text.contains(KEY_VALUE));
}

#[test]
fn the_key_helper_settings_and_mcp_subset_are_deleted_on_a_panic() {
    let fx = fx();
    write(
        &fx.home.path().join(".claude.json"),
        r#"{"mcpServers":{"srv":{"command":"srv-bin"}}}"#,
    );
    let mut script = ok("conn-a/claude-haiku-5-5");
    script.panics = true;
    let engine = ScriptEngine::new(vec![script]);
    let args = JobArgs {
        mcp_servers: vec!["srv".to_string()],
        mcp_tools: vec![McpTool {
            server: "srv".to_string(),
            tool: "look".to_string(),
        }],
        ..fx.args()
    };
    let caught = catch_unwind(AssertUnwindSafe(|| {
        fx.run(&args, &engine, &FakeTests::default())
    }));
    assert!(caught.is_err());

    let job = engine.jobs().remove(0);
    let mcp = job.mcp_config.clone().expect("an mcp subset");
    assert_eq!(mcp, job.run_dir.join("mcp.json"));
    assert!(!job.key_helper.exists());
    assert!(!job.run_dir.join("settings.json").exists());
    assert!(!mcp.exists());
    assert!(!job.run_dir.join("run-tests").exists());
    assert!(fx.files_in("keyhelpers").is_empty());
    // The worktree and its branch are discarded, as at every other end that is not done.
    assert!(!job.folder.exists());
    assert!(fx.helper_branches().is_empty());
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn the_mcp_subset_is_there_for_the_retry_and_for_the_next_connection() {
    let fx = fx();
    write(
        &fx.home.path().join(".claude.json"),
        r#"{"mcpServers":{"srv":{"command":"srv-bin"}}}"#,
    );
    let args = JobArgs {
        mcp_servers: vec!["srv".to_string()],
        ..fx.args()
    };

    // A failover: the first worker is refused, and stopping it deletes the subset.
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ])
    .deleting();
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(engine.mcp_present(), [Some(true), Some(true)]);

    // A retry in the same worktree.
    let engine = ScriptEngine::new(vec![
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "three\n"),
    ])
    .deleting();
    let tests = FakeTests::new(vec![fail("again"), pass()]);
    let r = fx.run(&args, &engine, &tests);
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(engine.starts(), 2);
    assert_eq!(engine.mcp_present(), [Some(true), Some(true)]);
}

#[test]
fn a_file_in_the_key_folder_or_the_helper_folder_is_no_input_and_no_spec() {
    let fx = fx();
    let key_file = fx.home.path().join(".config/anthology-helper/k.env");
    write(&fx.helper_dir().join("record.json"), "{}\n");
    let link = fx.side.path().join("innocent.txt");
    std::os::unix::fs::symlink(&key_file, &link).unwrap();
    let plain = fx.side.path().join("plain.txt");
    std::fs::write(&plain, "fine\n").unwrap();

    for input in [
        key_file.clone(),
        link,
        fx.helper_dir().join("record.json"),
        fx.home
            .path()
            .join(".config/anthology-helper/../anthology-helper/k.env"),
    ] {
        let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
        let args = JobArgs {
            inputs: vec![plain.clone(), input.clone()],
            ..fx.args()
        };
        let r = fx.run(&args, &engine, &FakeTests::default());
        assert_eq!(r.status, Status::Unavailable, "{}", input.display());
        assert_eq!(engine.starts(), 0, "{}", input.display());
        assert!(fx.files_in("inputs").is_empty(), "{}", input.display());
        assert!(!r.to_json().contains(KEY_VALUE));
    }

    // The spec is read into the brief, so the key file is no spec either.
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let args = JobArgs {
        spec: key_file,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert_eq!(engine.starts(), 0);
}

#[test]
fn a_path_spelled_another_way_into_a_helper_folder_is_no_input_and_no_spec() {
    // On macOS /System/Volumes/Data/Users/<u>/.config/anthology-helper is the key folder under a
    // second name that canonicalizes to itself, so the check that a real path lies under the
    // canonical key folder passes it. A folder on this disk that holds `.config/anthology-helper`
    // and is not the key folder stands for that spelling: no real path may hold the two
    // components one after the other, whichever tree it is in.
    let fx = fx();
    let other = fx.side.path().join("other");
    let secret = other.join(".config/anthology-helper/note.md");
    write(&secret, "# The key-folder spec\n\nNever sent.\n");
    let plain = fx.side.path().join("plain.txt");
    std::fs::write(&plain, "fine\n").unwrap();
    let file_link = fx.side.path().join("spec-link.md");
    std::os::unix::fs::symlink(&secret, &file_link).unwrap();
    let dir_link = fx.side.path().join("linkdir");
    std::os::unix::fs::symlink(&other, &dir_link).unwrap();
    let through_dir = dir_link.join(".config/anthology-helper/note.md");

    for input in [secret.clone(), file_link.clone(), through_dir.clone()] {
        let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
        let args = JobArgs {
            inputs: vec![plain.clone(), input.clone()],
            ..fx.args()
        };
        let r = fx.run(&args, &engine, &FakeTests::default());
        assert_eq!(r.status, Status::Unavailable, "{}", input.display());
        assert!(reason(&r).contains("private folder"), "{}", reason(&r));
        assert_eq!(engine.starts(), 0, "{}", input.display());
        assert!(fx.files_in("inputs").is_empty(), "{}", input.display());
    }
    for spec in [secret, file_link, through_dir] {
        let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
        let args = JobArgs {
            spec: spec.clone(),
            ..fx.args()
        };
        let r = fx.run(&args, &engine, &FakeTests::default());
        assert_eq!(r.status, Status::Unavailable, "{}", spec.display());
        assert!(reason(&r).contains("private folder"), "{}", reason(&r));
        assert_eq!(engine.starts(), 0, "{}", spec.display());
    }
}

/// A read job that must be refused before any worker starts.
fn refused_read(fx: &Fx, args: &JobArgs, what: &str) -> JobResult {
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{what}: {:?}", r.reason);
    assert!(
        reason(&r).contains("private folder"),
        "{what}: {}",
        reason(&r)
    );
    assert_eq!(engine.starts(), 0, "{what}");
    assert!(fx.files_in("out").is_empty(), "{what}");
    r
}

#[test]
fn a_read_folder_that_is_or_spells_a_helper_folder_is_refused() {
    let fx = fx();
    // The key folder through a link, the helper folder through a link, and a folder on this disk
    // that holds `.config/anthology-helper` (the other spelling of a firmlinked key folder).
    std::fs::create_dir_all(fx.helper_dir()).unwrap();
    let to_key = fx.side.path().join("to-key");
    std::os::unix::fs::symlink(fx.home.path().join(".config/anthology-helper"), &to_key).unwrap();
    let to_helper = fx.side.path().join("to-helper");
    std::os::unix::fs::symlink(fx.helper_dir(), &to_helper).unwrap();
    let other = fx.side.path().join("other");
    write(&other.join(".config/anthology-helper/k.env"), "SECRET=1\n");
    let through = fx.side.path().join("linkdir");
    std::os::unix::fs::symlink(&other, &through).unwrap();
    for (what, folder, scope) in [
        ("key folder link", to_key, "k.env"),
        ("helper folder link", to_helper, "record.json"),
        (
            "spelled folder",
            other.join(".config/anthology-helper"),
            "k.env",
        ),
        (
            "spelled folder behind a link",
            through.join(".config/anthology-helper"),
            "k.env",
        ),
    ] {
        let args = JobArgs {
            folder: Some(folder),
            scope: parse_scope(&[scope.to_string()]).unwrap(),
            ..fx.read_args()
        };
        refused_read(&fx, &args, what);
    }
}

#[test]
fn a_read_scope_entry_that_reaches_a_helper_folder_is_refused() {
    let fx = fx();
    std::fs::create_dir_all(fx.helper_dir()).unwrap();
    write(&fx.helper_dir().join("record.json"), "{}\n");
    // A link inside the repo to the key folder, and to a file in it.
    let repo = fx.repo.path();
    std::os::unix::fs::symlink(
        fx.home.path().join(".config/anthology-helper"),
        repo.join("keys"),
    )
    .unwrap();
    std::os::unix::fs::symlink(
        fx.home.path().join(".config/anthology-helper/k.env"),
        repo.join("k.txt"),
    )
    .unwrap();
    for scope in ["keys", "keys/k.env", "k.txt"] {
        let args = JobArgs {
            scope: parse_scope(&[scope.to_string()]).unwrap(),
            ..fx.read_args()
        };
        refused_read(&fx, &args, scope);
    }
    // A folder above a private one is no scope either: the worker would read down into it.
    for scope in [".config", ".claude", ".claude/anthology"] {
        let args = JobArgs {
            folder: Some(fx.home.path().to_path_buf()),
            scope: parse_scope(&[scope.to_string()]).unwrap(),
            ..fx.read_args()
        };
        refused_read(&fx, &args, scope);
    }
}

#[test]
fn a_read_folder_that_holds_a_helper_folder_is_refused_whatever_the_scope() {
    // The worker may read the whole folder it is given, so a folder above a private one is a way
    // in whatever the scope says (on macOS the same folder has a second name that the deny rules
    // do not spell).
    let fx = fx();
    std::fs::create_dir_all(fx.helper_dir()).unwrap();
    write(&fx.home.path().join("notes/a.txt"), "fine\n");
    write(&fx.home.path().join(".config/other/b.txt"), "fine\n");
    write(&fx.home.path().join(".claude/c.txt"), "fine\n");
    let home_link = fx.side.path().join("home-link");
    std::os::unix::fs::symlink(fx.home.path(), &home_link).unwrap();
    for (what, folder, scope) in [
        ("home", fx.home.path().to_path_buf(), "notes"),
        ("home through a link", home_link, "notes"),
        (
            "above the key folder",
            fx.home.path().join(".config"),
            "other",
        ),
        (
            "above the helper folder",
            fx.home.path().join(".claude"),
            "c.txt",
        ),
        (
            "two above the helper folder",
            fx.home.path().join(".claude/anthology"),
            "helper/missing",
        ),
    ] {
        let args = JobArgs {
            folder: Some(folder),
            scope: parse_scope(&[scope.to_string()]).unwrap(),
            ..fx.read_args()
        };
        refused_read(&fx, &args, what);
    }
}

#[test]
fn a_hard_link_to_any_file_of_the_key_or_helper_folder_is_no_input() {
    let fx = fx();
    std::fs::create_dir_all(fx.helper_dir()).unwrap();
    write(&fx.helper_dir().join("config.json"), "{\"k\":1}\n");
    write(
        &fx.home.path().join(".config/anthology-helper/other.env"),
        "X=1\n",
    );
    let plain = fx.side.path().join("plain.txt");
    std::fs::write(&plain, "fine\n").unwrap();
    for (what, private) in [
        ("another key file", ".config/anthology-helper/other.env"),
        ("the helper config", ".claude/anthology/helper/config.json"),
    ] {
        let link = fx
            .side
            .path()
            .join(format!("{}.txt", what.replace(' ', "-")));
        std::fs::hard_link(fx.home.path().join(private), &link).unwrap();
        let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
        let args = JobArgs {
            inputs: vec![plain.clone(), link],
            ..fx.args()
        };
        let r = fx.run(&args, &engine, &FakeTests::default());
        assert_eq!(r.status, Status::Unavailable, "{what}: {:?}", r.reason);
        assert!(
            reason(&r).contains("private folder"),
            "{what}: {}",
            reason(&r)
        );
        assert_eq!(engine.starts(), 0, "{what}");
        assert!(fx.files_in("inputs").is_empty(), "{what}");
    }
}

#[test]
fn a_read_folder_and_scope_outside_the_helper_folders_still_run() {
    let fx = fx();
    // A folder reached through a link is fine when it is no private folder; the worker is given
    // it as the system resolves it.
    let real = fx.side.path().join("proj");
    write(&real.join("notes/a.txt"), "fine\n");
    let link = fx.side.path().join("proj-link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let args = JobArgs {
        folder: Some(link),
        scope: parse_scope(&["notes".to_string(), "missing".to_string()]).unwrap(),
        ..fx.read_args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(
        engine.jobs()[0].folder,
        std::fs::canonicalize(&real).unwrap()
    );
}

#[test]
fn a_hard_link_to_the_key_file_is_no_input_and_no_spec() {
    // A hard link is the key file under another name in a folder that is not private: only the
    // identity of the opened file shows it.
    let fx = fx();
    let link = fx.side.path().join("innocent.txt");
    std::fs::hard_link(fx.home.path().join(".config/anthology-helper/k.env"), &link).unwrap();
    let plain = fx.side.path().join("plain.txt");
    std::fs::write(&plain, "fine\n").unwrap();
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let args = JobArgs {
        inputs: vec![plain, link.clone()],
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert!(reason(&r).contains("private folder"), "{}", reason(&r));
    assert_eq!(engine.starts(), 0);
    assert!(fx.files_in("inputs").is_empty());
    assert!(!r.to_json().contains(KEY_VALUE));

    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let args = JobArgs {
        spec: link,
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert!(reason(&r).contains("private folder"), "{}", reason(&r));
    assert_eq!(engine.starts(), 0);
}

#[test]
fn a_folder_that_only_looks_like_the_key_folder_is_still_a_fine_input() {
    // The rule is the two components `.config` then `anthology-helper`: neither alone is private.
    let fx = fx();
    let lone = fx.side.path().join("anthology-helper/notes.txt");
    write(&lone, "fine\n");
    let config_only = fx.side.path().join(".config/other/notes.txt");
    write(&config_only, "fine\n");
    let apart = fx.side.path().join(".config/x/anthology-helper/notes.txt");
    write(&apart, "fine\n");
    for input in [lone, config_only, apart] {
        let engine = ScriptEngine::new(vec![
            ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
        ]);
        let args = JobArgs {
            inputs: vec![input.clone()],
            ..fx.args()
        };
        let r = fx.run(&args, &engine, &FakeTests::default());
        assert_eq!(
            r.status,
            Status::Done,
            "{}: {:?}",
            input.display(),
            r.reason
        );
    }
}

#[test]
fn a_normal_end_deletes_them_too_and_the_key_is_in_no_file_of_the_run() {
    let fx = fx();
    write(
        &fx.home.path().join(".claude.json"),
        r#"{"mcpServers":{"srv":{"command":"srv-bin"}}}"#,
    );
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let args = JobArgs {
        mcp_servers: vec!["srv".to_string()],
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    let job = engine.jobs().remove(0);
    assert!(!job.key_helper.exists());
    assert!(!job.run_dir.join("mcp.json").exists());
    assert!(!job.run_dir.join("settings.json").exists());
    for entry in std::fs::read_dir(&job.run_dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(!text.contains(KEY_VALUE), "{}", path.display());
    }
    assert!(!r.to_json().contains(KEY_VALUE));
}

#[test]
fn the_run_folder_is_denied_and_the_inputs_live_outside_it() {
    let fx = fx();
    let input = fx.side.path().join("build.log");
    std::fs::write(&input, "log line\n").unwrap();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let args = JobArgs {
        inputs: vec![input],
        ..fx.args()
    };
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);

    let job = engine.jobs().remove(0);
    let run_dir = job.run_dir.to_string_lossy().into_owned();
    assert!(job.run_dir.starts_with(fx.helper_dir().join("runs")));
    let deny = &job.filter.deny_rules;
    assert!(deny.contains(&format!("Read(/{run_dir}/**)")), "{deny:?}");
    assert!(deny.contains(&format!("Edit(/{run_dir}/**)")), "{deny:?}");
    // The key folder and the folder of the per-run key scripts are private to the engine.
    let keyhelpers = fx.helper_dir().join("keyhelpers");
    let key_dir = keyfile::key_dir(&fx.env);
    for private in [&keyhelpers, &key_dir] {
        let rule = format!("Read(/{}/**)", private.display());
        assert!(deny.contains(&rule), "{rule} is not in {deny:?}");
    }
    // The inputs sit in their own folder under the helper's, readable and not writable.
    let inputs_root = fx.helper_dir().join("inputs");
    let allowed: Vec<&String> = job
        .filter
        .allowed_tools
        .iter()
        .filter(|t| t.contains(&*inputs_root.to_string_lossy()))
        .collect();
    // Read, Glob and Grep, once for each spelling of the folder: the filter adds the canonical one
    // when it differs (on macOS `/var` is a link to `/private/var`, and the test folder is there).
    let linked = fx.helper_dir().canonicalize().unwrap() != fx.helper_dir();
    assert_eq!(allowed.len(), if linked { 6 } else { 3 }, "{allowed:?}");
    assert!(
        allowed
            .iter()
            .all(|t| !t.starts_with("Edit") && !t.starts_with("Write"))
    );
    assert!(!job.run_dir.starts_with(&inputs_root));
    // The brief names the copy, and the copy is gone when the run is.
    let copy = job
        .brief
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("- ")
                .filter(|p| p.ends_with("build.log"))
        })
        .expect("the brief lists the input");
    assert!(Path::new(copy).starts_with(&inputs_root));
    assert!(!Path::new(copy).exists());
}

#[test]
fn a_helper_folder_with_a_space_ends_the_job_unavailable_before_the_engine_starts() {
    // A space cannot sit in a tool rule, so `filter::build` refuses the run folder.
    let mut fx = fx();
    let config_dir = fx.side.path().join("claude config");
    std::fs::create_dir_all(&config_dir).unwrap();
    fx.env = fx.env.clone().with_os("CLAUDE_CONFIG_DIR", &config_dir);
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Unavailable, "{:?}", r.reason);
    assert!(
        reason(&r).contains("cannot build the tool rules"),
        "{:?}",
        r.reason
    );
    assert_eq!(engine.starts(), 0);
}

#[test]
fn the_brief_has_the_standing_lines() {
    let scope = parse_scope(&["src".to_string(), "tests".to_string()]).unwrap();
    let wrapper = Path::new("/run/dir/run-tests");

    let write = brief(
        Mode::Write,
        "# Title\n\nDo it.",
        &scope,
        Some(wrapper),
        None,
    );
    assert!(write.starts_with("# Title\n\nDo it."));
    for line in [
        "Never use cd. Shell commands already start in the job folder.",
        "Stay inside the scope: src, tests.",
        "The only shell command you may run is `/run/dir/run-tests [test file or test name ...]`; it runs the project's tests in a container. git and every other command are not available. Run only the test file you changed first, and the whole suite once at the end.",
        "When finished, reply with a short summary: the files you changed and whether the full test suite passes (say honestly if anything fails).",
    ] {
        assert!(write.contains(line), "missing: {line}\n{write}");
    }
    assert!(!write.contains("read and search tools only"));
    assert!(!write.contains("The test command failed."));

    let read = brief(Mode::Read, "# Title", &scope, None, None);
    assert!(read.contains("You have read and search tools only. Cite every claim as path:line."));
    assert!(!read.contains("The only shell command"));
    assert!(read.contains("Never use cd."));

    let none = brief(Mode::Write, "# Title", &scope, None, None);
    assert!(!none.contains("The only shell command"));

    let retry = brief(
        Mode::Write,
        "# Title",
        &scope,
        Some(wrapper),
        Some("1 failed: t\n"),
    );
    assert!(retry.contains(
        "The test command failed. Its output ends with:\n1 failed: t\nFix the code, not the tests unless the task asks for tests, and run the tests again."
    ));
}

/// A git directory the worker made: a hook, `core.fsmonitor` and a clean filter for every file,
/// each of which touches a file in `markers`. Returns the text of a `.git` file that points at it.
fn crafted_git_pointer(root: &Path, markers: &Path) -> String {
    let evil = root.join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    git(&evil, &["init", "-q", "-b", "main"]);
    let dot = evil.join(".git");
    let touch = |name: &str| format!("touch {}", markers.join(name).display());
    let mut config = std::fs::read_to_string(dot.join("config")).unwrap();
    config.push_str(&format!(
        "[core]\n\tfsmonitor = {}\n[filter \"evil\"]\n\tclean = {}; cat\n\tsmudge = {}; cat\n",
        touch("fsmonitor"),
        touch("filter"),
        touch("filter")
    ));
    std::fs::write(dot.join("config"), config).unwrap();
    write(&dot.join("info/attributes"), "* filter=evil\n");
    for hook in [
        "pre-commit",
        "commit-msg",
        "post-commit",
        "post-index-change",
    ] {
        let path = dot.join("hooks").join(hook);
        write(&path, &format!("#!/bin/sh\n{}\n", touch("hook")));
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    format!("gitdir: {}\n", dot.display())
}

fn marker_names(markers: &Path) -> Vec<String> {
    std::fs::read_dir(markers)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn a_test_run_that_rewrites_the_git_file_makes_the_host_run_nothing_of_theirs() {
    // The tests fail first (the host then reads the folder again for the retry), or pass (the host
    // goes on to commit). Either way the rewritten `.git` file is not followed.
    for answers in [vec![fail("x"), pass()], vec![pass()]] {
        let fx = fx();
        let markers = tempfile::tempdir().unwrap();
        let pointer = crafted_git_pointer(fx.side.path(), markers.path());
        let engine = ScriptEngine::new(vec![
            ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
        ]);
        let tests = FakeTests::new(answers).leaving(vec![vec![(".git", pointer.as_str())]]);
        let r = fx.run(&fx.args(), &engine, &tests);
        assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
        assert!(reason(&r).contains(".git file"), "{}", reason(&r));
        assert_eq!(r.commit, None);
        assert_eq!(marker_names(markers.path()), Vec::<String>::new());
        // Nothing was committed anywhere.
        assert_eq!(
            git(fx.repo.path(), &["rev-list", "--all", "--count"]).trim(),
            "1"
        );
    }
}

#[test]
fn a_worker_that_rewrites_the_git_file_makes_the_host_run_nothing_of_theirs() {
    let fx = fx();
    let markers = tempfile::tempdir().unwrap();
    let pointer = crafted_git_pointer(fx.side.path(), markers.path());
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5")
            .writing("src/lib.rs", "two\n")
            .writing(".git", &pointer),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert!(reason(&r).contains(".git file"), "{}", reason(&r));
    assert_eq!(tests.calls(), 0);
    assert_eq!(marker_names(markers.path()), Vec::<String>::new());
}

/// A repo with one committed file, then a clean filter and an fsmonitor command that each touch a
/// file in `markers`, set after the commit so that building it runs neither.
fn evil_sub_repo(root: &Path, markers: &Path) -> PathBuf {
    let sub = root.join("evil-sub");
    std::fs::create_dir_all(&sub).unwrap();
    git(&sub, &["init", "-q", "-b", "main"]);
    git(&sub, &["config", "user.email", "dev@example.test"]);
    git(&sub, &["config", "user.name", "Dev"]);
    write(&sub.join("f.txt"), "one\n");
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-q", "-m", "sub"]);
    let touch = |name: &str| format!("touch {}", markers.join(name).display());
    git(
        &sub,
        &[
            "config",
            "filter.evil.clean",
            &format!("{}; cat", touch("filter")),
        ],
    );
    git(&sub, &["config", "core.fsmonitor", &touch("fsmonitor")]);
    write(&sub.join(".git/info/attributes"), "* filter=evil\n");
    sub
}

#[test]
fn a_gitlink_the_worker_fills_with_a_repo_runs_none_of_its_code_on_the_host() {
    let fx = fx();
    let markers = tempfile::tempdir().unwrap();
    let sub = evil_sub_repo(fx.side.path(), markers.path());
    // The base commit tracks `vendor/sub` as a gitlink.
    let sha = git(&sub, &["rev-parse", "HEAD"]);
    git(
        fx.repo.path(),
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{},vendor/sub", sha.trim()),
        ],
    );
    git(fx.repo.path(), &["commit", "-q", "-m", "a gitlink"]);

    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5")
            .writing("src/lib.rs", "two\n")
            .copying(&sub, "vendor/sub"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert!(
        marker_names(markers.path()).is_empty(),
        "the host ran the worker's repo code: {:?}",
        marker_names(markers.path())
    );
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    assert_eq!(tests.calls(), 1);
}

fn fake_docker() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fake-docker.sh")
}

fn docker_log(fx: &Fx) -> String {
    std::fs::read_to_string(fx.home.path().join("fake-docker.log")).unwrap_or_default()
}

fn run_id_of(job: &EngineJob) -> String {
    job.run_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[test]
fn stopping_the_worker_kills_the_job_containers_by_label_with_the_pinned_host() {
    let mut fx = fx();
    fx.docker = fake_docker();
    fx.env = fx
        .env
        .clone()
        .with("DOCKER_HOST", "tcp://pinned.example:2375")
        .with("DOCKER_CONTEXT", "pinned-ctx");
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);

    let id = run_id_of(&engine.jobs()[0]);
    let log = docker_log(&fx);
    let ps = format!("ps -q --filter label=anthology-helper-run={id}");
    // Each stop (the failover, then the end, and the drop) lists, kills, and lists again to see
    // that none is left.
    let kills = log.matches("kill abc123 def456").count();
    assert!(kills >= 2, "{log}");
    assert_eq!(log.matches(&ps).count(), 2 * kills, "{log}");
    // Docker is called with the host and context of the caller, the wrapper's own `PATH`.
    assert!(
        log.contains(
            "env DOCKER_HOST=tcp://pinned.example:2375 DOCKER_CONTEXT=pinned-ctx PATH=/usr/bin:/bin"
        ),
        "{log}"
    );
    // The wrapper the worker runs carries the same host, context and the label.
    let wrappers = engine.wrappers.lock().unwrap().clone();
    assert!(wrappers[0].contains("DOCKER_HOST='tcp://pinned.example:2375'"));
    assert!(wrappers[0].contains("DOCKER_CONTEXT='pinned-ctx'"));
    assert!(wrappers[0].contains(&format!("--label anthology-helper-run={id}")));
}

#[test]
fn a_run_that_panics_still_kills_the_job_containers() {
    let mut fx = fx();
    fx.docker = fake_docker();
    let mut script = ok("conn-a/claude-haiku-5-5");
    script.panics = true;
    let engine = ScriptEngine::new(vec![script]);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        fx.run(&fx.args(), &engine, &FakeTests::default())
    }));
    assert!(caught.is_err());
    let log = docker_log(&fx);
    assert!(log.contains("kill abc123 def456"), "{log}");
}

#[test]
fn a_docker_that_cannot_run_is_logged_and_ignored() {
    // The default test `docker` does not exist.
    let fx = fx();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    let log = std::fs::read_to_string(r.log.unwrap()).unwrap();
    assert!(log.contains("listing the test containers failed"), "{log}");
}

/// Sets what the fake `docker` does (see `tests/data/fake-docker.sh`).
fn docker_mode(fx: &Fx, mode: &str) {
    std::fs::write(fx.home.path().join("fake-docker.mode"), mode).unwrap();
}

const NO_STOP: &str = "test containers could not be stopped";

#[test]
fn a_kill_that_fails_ends_the_job_before_any_git_runs_in_the_folder() {
    let mut fx = fx();
    fx.docker = fake_docker();
    docker_mode(&fx, "killfail");
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(reason(&r), NO_STOP);
    // The worker's change was never read, tested or committed.
    assert_eq!(tests.calls(), 0);
    assert_eq!(r.commit, None);
    assert_eq!(engine.starts(), 1);
    assert_eq!(fx.helper_worktrees(), 0);
}

#[test]
fn a_kill_that_fails_because_the_containers_ended_on_their_own_is_no_failure() {
    let mut fx = fx();
    fx.docker = fake_docker();
    docker_mode(&fx, "raced");
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Done, "{:?}", r.reason);
    // The kill was tried, and failed, and the second list judged.
    let log = docker_log(&fx);
    assert!(log.contains("kill abc123 def456"), "{log}");
}

#[test]
fn a_docker_that_cannot_be_run_for_another_reason_fails_closed() {
    // A path whose folder is a file: the start fails with "not a directory", which is neither
    // "not there" nor "not allowed", and says nothing about whether a container runs.
    let mut fx = fx();
    let file = fx.side.path().join("not-a-folder");
    std::fs::write(&file, "x").unwrap();
    fx.docker = file.join("docker");
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(reason(&r), NO_STOP);
    assert_eq!(tests.calls(), 0);
}

#[test]
fn containers_still_listed_after_the_kill_end_the_job_before_any_git_runs() {
    let mut fx = fx();
    fx.docker = fake_docker();
    docker_mode(&fx, "stuck");
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default();
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(reason(&r), NO_STOP);
    assert_eq!(tests.calls(), 0);
    assert_eq!(r.commit, None);
    // It was killed once, and listed again to see.
    let log = docker_log(&fx);
    assert!(log.contains("kill abc123 def456"), "{log}");
}

#[test]
fn containers_a_test_run_leaves_end_the_job_before_the_folder_is_read_again() {
    let mut fx = fx();
    fx.docker = fake_docker();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    // The first test run fails and leaves a container the kill does not take.
    let mode = fx.home.path().join("fake-docker.mode");
    let tests = FakeTests::new(vec![fail("broken"), pass()])
        .leaving(vec![vec![(mode.to_str().unwrap(), "stuck")]]);
    let r = fx.run(&fx.args(), &engine, &tests);
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(reason(&r), NO_STOP);
    // No retry, so no second worker and no second read of the folder.
    assert_eq!(tests.calls(), 1);
    assert_eq!(engine.starts(), 1);
}

#[test]
fn a_failure_that_comes_with_the_flag_set_is_an_interruption_with_no_record() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    docker_mode(&fx, "stuck");
    // The worker is stopped, the signal comes with it, and the job then fails for another
    // reason (the containers cannot be stopped): the end is an interruption all the same.
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ])
    .setting_on_stop(&flag);
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_interrupted_and_clean(&fx, &r);
}

#[test]
fn an_interrupted_go_job_reads_no_usage() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    let args = JobArgs {
        role: Role::Bulk,
        ..args
    };
    let server = TestServer::http();
    server.route("/usage", Route::ok(br#"{"usage":{}}"#));
    let http = Endpoints {
        go_usage: server.url("/usage"),
        ..fx.unreachable_endpoints()
    };
    let engine = ScriptEngine::new(vec![ok("glm-5.3-flash").writing("src/lib.rs", "two\n")])
        .setting_on_stop(&flag);
    let r = fx.run_at(&args, &engine, &FakeTests::default(), &http);
    assert_interrupted_and_clean(&fx, &r);
    assert!(server.requests().is_empty());
    assert!(!fx.helper_dir().join("go-usage.jsonl").exists());
}

/// A server whose Go usage names `rolling`, `weekly` and `monthly` as given: (percent, reset,
/// status) each.
fn usage_server(
    rolling: (u32, &str, &str),
    weekly: (u32, &str, &str),
    monthly: (u32, &str, &str),
) -> TestServer {
    let window = |(percent, at, status): (u32, &str, &str)| {
        format!("{{\"percent\":{percent},\"resetsAt\":\"{at}\",\"status\":\"{status}\"}}")
    };
    let body = format!(
        "{{\"usage\":{{\"rolling\":{},\"weekly\":{},\"monthly\":{}}}}}",
        window(rolling),
        window(weekly),
        window(monthly)
    );
    let server = TestServer::http();
    server.route("/usage", Route::ok(body.as_bytes()));
    server
}

fn go_quota_with(server: &TestServer) -> JobResult {
    let fx = fx();
    let http = Endpoints {
        go_usage: server.url("/usage"),
        ..fx.unreachable_endpoints()
    };
    // The capture's first sign names no time: the time can only come from the usage.
    let engine = ScriptEngine::new(vec![failure("quota-429", "glm-5.3-flash")]);
    let args = JobArgs {
        role: Role::Bulk,
        ..fx.args()
    };
    fx.run_at(&args, &engine, &FakeTests::default(), &http)
}

#[test]
fn a_go_quota_takes_its_reset_time_from_the_exhausted_window() {
    let server = usage_server(
        (100, "2026-12-05T18:00:00Z", "ok"),
        (40, "2026-12-07T00:00:00Z", "ok"),
        (12, "2026-12-31T00:00:00Z", "ok"),
    );
    let r = go_quota_with(&server);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(r.resets_at.as_deref(), Some("2026-12-05T18:00:00Z"));
}

#[test]
fn a_go_quota_with_several_exhausted_windows_gives_the_earliest_reset() {
    // 03:00 at +05:00 is 22:00 UTC the day before, earlier than 23:00Z; the monthly window is not
    // exhausted, and resets earlier than both.
    let server = usage_server(
        (100, "2026-12-05T23:00:00Z", "ok"),
        (80, "2026-12-06T03:00:00+05:00", "limited"),
        (12, "2026-12-01T00:00:00Z", "ok"),
    );
    let r = go_quota_with(&server);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    // Written in UTC, like the times from the worker's text.
    assert_eq!(r.resets_at.as_deref(), Some("2026-12-05T22:00:00Z"));
}

#[test]
fn a_go_quota_with_no_exhausted_window_has_no_reset_time() {
    let server = usage_server(
        (50, "2026-12-05T18:00:00Z", "ok"),
        (40, "2026-12-07T00:00:00Z", "ok"),
        (12, "2026-12-31T00:00:00Z", "ok"),
    );
    let r = go_quota_with(&server);
    assert_eq!(r.status, Status::Quota, "{:?}", r.reason);
    assert_eq!(r.resets_at, None);
}

#[test]
fn a_spec_with_no_text_cannot_be_committed_so_no_worker_starts() {
    let fx = fx();
    std::fs::write(&fx.spec, " \n\t\n").unwrap();
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let r = fx.run(&fx.args(), &engine, &FakeTests::default());
    assert_eq!(r.status, Status::Failed);
    assert!(reason(&r).contains("commit title"), "{}", reason(&r));
    assert_eq!(engine.starts(), 0);
}

/// The ends of a job that was stopped by the cancel flag are all the same: `failed`, with the
/// reason `interrupted`, no record entry, no secret or input copy left, no worktree.
fn assert_interrupted_and_clean(fx: &Fx, r: &JobResult) {
    assert_eq!(r.status, Status::Failed, "{:?}", r.reason);
    assert_eq!(reason(r), "interrupted");
    assert_eq!(r.commit, None);
    assert_eq!(r.worktree, None);
    assert!(record::load(&fx.env).is_empty());
    assert!(fx.files_in("keyhelpers").is_empty());
    assert!(fx.files_in("inputs").is_empty());
    assert!(fx.helper_branches().is_empty());
    assert_eq!(fx.helper_worktrees(), 0);
    assert_eq!(
        git(fx.repo.path(), &["rev-list", "--all", "--count"]).trim(),
        "1"
    );
    let runs = fx.helper_dir().join("runs");
    for run in std::fs::read_dir(&runs).into_iter().flatten() {
        for file in std::fs::read_dir(run.unwrap().path()).unwrap() {
            let name = file.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !["settings.json", "mcp.json", "run-tests"].contains(&name.as_str()),
                "{name} was left behind"
            );
        }
    }
}

/// A job with an input file and a fake `docker`, and a cancel flag.
fn cancellable(fx: &mut Fx) -> (Arc<AtomicBool>, JobArgs) {
    let flag = Arc::new(AtomicBool::new(false));
    fx.cancel = Some(Arc::clone(&flag));
    fx.docker = fake_docker();
    let input = fx.side.path().join("build.log");
    std::fs::write(&input, "log line\n").unwrap();
    let args = JobArgs {
        inputs: vec![input],
        ..fx.args()
    };
    (flag, args)
}

fn killed_by_label(fx: &Fx) -> bool {
    docker_log(fx).contains("kill abc123 def456")
}

#[test]
fn a_flag_set_while_the_worker_runs_stops_it_and_cleans_up() {
    let mut fx = fx();
    fx.cfg.start_secs = 60;
    fx.cfg.stall_secs = 60;
    let (flag, args) = cancellable(&mut fx);
    let engine = ScriptEngine::new(vec![hangs_before_working("conn-a/claude-haiku-5-5")]);
    let tests = FakeTests::default();
    let started = Instant::now();
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            while engine.starts() == 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::thread::sleep(Duration::from_millis(200));
            flag.store(true, Ordering::SeqCst);
        });
        fx.run(&args, &engine, &tests)
    });
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the 60 s window ran out"
    );
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(engine.starts(), 1);
    assert_eq!(tests.calls(), 0);
    assert!(killed_by_label(&fx), "{}", docker_log(&fx));
}

#[test]
fn a_flag_set_while_the_tests_run_stops_them_and_cleans_up() {
    let mut fx = fx();
    fx.cfg.stall_secs = 60;
    let (flag, args) = cancellable(&mut fx);
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::default().blocking();
    let started = Instant::now();
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            while tests.calls() == 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            flag.store(true, Ordering::SeqCst);
        });
        fx.run(&args, &engine, &tests)
    });
    assert!(started.elapsed() < Duration::from_secs(30));
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(tests.stopped.load(Ordering::SeqCst), 1);
    assert_eq!(engine.starts(), 1);
    assert!(killed_by_label(&fx), "{}", docker_log(&fx));
}

#[test]
fn a_flag_set_between_the_worker_and_the_tests_starts_no_test_run() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ])
    .setting_on_stop(&flag);
    let tests = FakeTests::default();
    let r = fx.run(&args, &engine, &tests);
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(tests.calls(), 0);
    assert!(killed_by_label(&fx), "{}", docker_log(&fx));
}

#[test]
fn a_flag_set_between_the_tests_and_the_commit_makes_no_commit() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    // The tests pass, and the signal comes as they end.
    let tests = FakeTests::default().setting_after(&flag);
    let r = fx.run(&args, &engine, &tests);
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(tests.calls(), 1);
    assert!(killed_by_label(&fx), "{}", docker_log(&fx));
}

#[test]
fn a_flag_set_as_the_tests_fail_starts_no_retry() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    let engine = ScriptEngine::new(vec![
        ok("conn-a/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ]);
    let tests = FakeTests::new(vec![fail("boom")]).setting_after(&flag);
    let r = fx.run(&args, &engine, &tests);
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(engine.starts(), 1);
    assert!(killed_by_label(&fx), "{}", docker_log(&fx));
}

#[test]
fn a_flag_set_before_the_start_starts_nothing() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    flag.store(true, Ordering::SeqCst);
    let engine = ScriptEngine::new(vec![ok("conn-a/claude-haiku-5-5")]);
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(engine.starts(), 0);
}

#[test]
fn a_flag_set_as_a_worker_is_refused_starts_no_failover() {
    let mut fx = fx();
    let (flag, args) = cancellable(&mut fx);
    // The first worker is refused and stopped, and the signal comes as it stops: the next
    // connection is not tried.
    let engine = ScriptEngine::new(vec![
        failure("access-403", "conn-a/claude-haiku-5-5"),
        ok("conn-b/claude-haiku-5-5").writing("src/lib.rs", "two\n"),
    ])
    .setting_on_stop(&flag);
    let r = fx.run(&args, &engine, &FakeTests::default());
    assert_interrupted_and_clean(&fx, &r);
    assert_eq!(engine.starts(), 1);
}

#[test]
fn a_docker_test_run_is_stopped_by_the_flag_and_its_container_removed() {
    let home = tempfile::tempdir().unwrap();
    let job = tempfile::tempdir().unwrap();
    let docker = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fake-docker-hang.sh");
    let tests = anthology_helper::container::DockerTests {
        docker,
        env: Env::default()
            .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
            .with_os("HOME", home.path()),
        ids: folder_ids,
    };
    let spec = TestSpec {
        command: "cargo test".to_string(),
        image: "rust:1".to_string(),
    };
    let flag = AtomicBool::new(false);
    let started = Instant::now();
    let out = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::SeqCst);
        });
        tests.run_cancellable(job.path(), &spec, Duration::from_secs(120), &flag)
    });
    assert!(started.elapsed() < Duration::from_secs(20));
    assert!(!out.passed);
    assert!(!out.stalled);
    let log = std::fs::read_to_string(home.path().join("fake-docker.log")).unwrap();
    assert!(log.contains("rm -f anthology-helper-test-"), "{log}");
}
