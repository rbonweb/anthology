//! `anthology helper run`: one helper job, from the command line to one line of JSON.
//!
//! ```text
//! anthology helper run --mode write|read --spec FILE --scope PATH[,PATH...]
//!     [--role default|bulk|harder|fallback] [--plan-out] [--mcp SERVER]... [--mcp-tool SERVER/TOOL]...
//!     [--skill NAME]... [--test COMMAND --test-image IMAGE] [--writes-tests] [--urgent]
//!     [--untrusted] [--folder PATH] [--base REF] [--out FILE] [--input FILE]...
//! ```
//!
//! stdout is `JobResult::to_json()` and a newline; the exit code is `exit_code(status)` (done 0,
//! failed 1, quota 3, unavailable 4). A usage error exits 2 with a line on stderr and nothing on
//! stdout. A gate that fails prints an `unavailable` result with its reason and starts nothing.
//!
//! This file reads the world (the switch, the `claude` program, Docker, the config, the key file)
//! and hands it to `anthology_helper::gate`; the job itself is `anthology_helper::run::run_job`.
//!
//! `SIGTERM`, `SIGINT` and `SIGHUP` set a cancel flag (`Arc<AtomicBool>`, [`Interrupt::cancel`]).
//! The engine's run is wrapped so that it stops the worker, and everything it started, when the
//! flag is set; the job then unwinds as for any failed worker, so its files, worktree and test
//! container are cleaned up by their owners. The process never exits from the signal thread
//! while the job runs, except on a second signal, the last resort of a user who will not wait.
//! After the job the exit code is the result's; a result that is not `done` after a signal exits
//! 128 plus the signal, as a shell reports a death by it.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anthology_core::git::find_on_absolute_path;
use anthology_core::{Env, sys};
use anthology_helper::claude::{self, ClaudeCodeEngine};
use anthology_helper::config::{self, EngineKind, Mode, Role};
use anthology_helper::container::{DockerTests, TestSpec};
use anthology_helper::engine::{Engine, EngineJob, EngineRun, Next};
use anthology_helper::gate::{LazyInputs, gate_lazy};
use anthology_helper::http::Endpoints;
use anthology_helper::keyfile;
use anthology_helper::mcp::{self, McpTool};
use anthology_helper::result::{JobResult, Status, exit_code};
use anthology_helper::run::{Deps, JobArgs, run_job};
use anthology_helper::scope::parse_scope;
use anthology_helper::store::Tokens;
use anthology_runtime::project::{self, Switch};

use crate::cmd::Output;

/// How long `docker info` may take before Docker counts as not running.
const DOCKER_INFO_TIME: Duration = Duration::from_secs(10);
/// How often a waiting worker run looks whether a signal came.
const SLICE: Duration = Duration::from_millis(100);
/// The reason for a job that asks for a folder this version cannot trust (Task 25).
const UNTRUSTED: &str = "untrusted folders are not supported yet";
/// The variables `docker` gets: where the daemon is and where its config is, nothing else.
const DOCKER_VARS: [&str; 11] = [
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "TMPDIR",
    "XDG_RUNTIME_DIR",
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
    "DOCKER_CONFIG",
    "DOCKER_TLS_VERIFY",
    "DOCKER_CERT_PATH",
];

/// Runs `anthology helper run …`; `args` are the arguments after `run`.
pub fn run(args: &[OsString]) -> Output {
    let flags = match parse(args) {
        Ok(flags) => flags,
        Err(message) => return Output::usage(&message),
    };
    let env = Env::from_process();
    let Ok(cwd) = std::env::current_dir() else {
        return report(&ended(
            Status::Unavailable,
            flags.mode,
            flags.role,
            "cannot read the working folder",
        ));
    };
    let stop = Arc::new(Interrupt::default());
    if watch_signals(&stop).is_err() {
        return report(&ended(
            Status::Unavailable,
            flags.mode,
            flags.role,
            "cannot install the signal handler",
        ));
    }
    let mut out = run_with(&flags, &env, &cwd, &stop);
    // A done job keeps its code: the work is finished and committed.
    if let Some(sig) = stop.caught()
        && out.code != exit_code(Status::Done)
    {
        out.code = 128 + sig;
    }
    out
}

/// What the command line asked for.
struct Flags {
    mode: Mode,
    role: Role,
    plan_out: bool,
    spec: PathBuf,
    scope: Vec<String>,
    mcp_servers: Vec<String>,
    mcp_tools: Vec<McpTool>,
    skills: Vec<String>,
    test: Option<TestSpec>,
    writes_tests: bool,
    urgent: bool,
    untrusted: bool,
    folder: Option<PathBuf>,
    base: String,
    out: Option<PathBuf>,
    inputs: Vec<PathBuf>,
}

/// The flags, or the usage message for the first fault.
fn parse(args: &[OsString]) -> Result<Flags, String> {
    use lexopt::prelude::*;
    let mut p = lexopt::Parser::from_args(args.iter().cloned());
    let mut mode = None;
    let mut spec = None;
    let mut scope: Vec<String> = Vec::new();
    let mut f = Flags {
        mode: Mode::Write,
        role: Role::Default,
        plan_out: false,
        spec: PathBuf::new(),
        scope: Vec::new(),
        mcp_servers: Vec::new(),
        mcp_tools: Vec::new(),
        skills: Vec::new(),
        test: None,
        writes_tests: false,
        urgent: false,
        untrusted: false,
        folder: None,
        base: "HEAD".to_string(),
        out: None,
        inputs: Vec::new(),
    };
    let (mut test, mut image) = (None, None);
    let bad = |e: lexopt::Error| e.to_string();
    while let Some(arg) = p.next().map_err(bad)? {
        // The text value of the flag `name`.
        let text = |p: &mut lexopt::Parser, name: &str| -> Result<String, String> {
            p.value()
                .map_err(bad)?
                .into_string()
                .map_err(|_| format!("{name} needs text that is valid UTF-8"))
        };
        match arg {
            Long("mode") => {
                let v = text(&mut p, "--mode")?;
                mode = Some(Mode::parse(&v).ok_or("--mode must be write or read")?);
            }
            Long("role") => {
                let v = text(&mut p, "--role")?;
                f.role =
                    Role::parse(&v).ok_or("--role must be default, bulk, harder or fallback")?;
            }
            Long("spec") => spec = Some(PathBuf::from(p.value().map_err(bad)?)),
            Long("scope") => {
                let v = text(&mut p, "--scope")?;
                scope.extend(v.split(',').map(str::to_string));
            }
            Long("plan-out") => f.plan_out = true,
            Long("mcp") => f.mcp_servers.push(text(&mut p, "--mcp")?),
            Long("mcp-tool") => {
                let v = text(&mut p, "--mcp-tool")?;
                f.mcp_tools.push(mcp::parse_tool(&v)?);
            }
            Long("skill") => f.skills.push(text(&mut p, "--skill")?),
            Long("test") => test = Some(text(&mut p, "--test")?),
            Long("test-image") => image = Some(text(&mut p, "--test-image")?),
            Long("writes-tests") => f.writes_tests = true,
            Long("urgent") => f.urgent = true,
            Long("untrusted") => f.untrusted = true,
            Long("folder") => f.folder = Some(PathBuf::from(p.value().map_err(bad)?)),
            Long("base") => {
                let v = text(&mut p, "--base")?;
                // A ref that starts with `-` would be read by git as an option.
                if v.starts_with('-') {
                    return Err("--base must be a ref, not an option".to_string());
                }
                f.base = v;
            }
            Long("out") => f.out = Some(PathBuf::from(p.value().map_err(bad)?)),
            Long("input") => f.inputs.push(PathBuf::from(p.value().map_err(bad)?)),
            other => return Err(other.unexpected().to_string()),
        }
    }
    f.mode = mode.ok_or("--mode is required (write or read)")?;
    f.spec = spec.ok_or("--spec is required")?;
    if scope.is_empty() {
        return Err("--scope is required".to_string());
    }
    // A bad scope is a usage error: the parse here is the check, `run_with` parses again.
    parse_scope(&scope)?;
    f.scope = scope;
    f.test = match (test, image) {
        (Some(command), Some(image)) => Some(TestSpec { command, image }),
        (Some(_), None) => return Err("--test needs --test-image".to_string()),
        (None, Some(_)) => return Err("--test-image needs --test".to_string()),
        (None, None) => None,
    };
    if f.mode == Mode::Read && f.out.is_none() {
        return Err("a read job needs --out".to_string());
    }
    Ok(f)
}

/// The command with its environment and working folder given.
fn run_with(flags: &Flags, env: &Env, cwd: &Path, stop: &Arc<Interrupt>) -> Output {
    let refuse = |reason: &str| report(&ended(Status::Unavailable, flags.mode, flags.role, reason));
    let repo = std::fs::canonicalize(project::repo_dir(cwd)).unwrap_or_else(|_| cwd.to_path_buf());
    if flags.untrusted {
        return refuse(UNTRUSTED);
    }
    // The job gets the folder as the system resolves it, the one that was checked.
    let folder = match &flags.folder {
        None => None,
        Some(given) => match std::fs::canonicalize(given) {
            Ok(real) if trusted(env, &real) => Some(real),
            Ok(_) => return refuse(UNTRUSTED),
            Err(_) => return refuse("folder not found"),
        },
    };

    // Each input is read only when the gate reaches it: a repo with the switch off never reads
    // the key file and never starts `docker`.
    let docker = find_on_absolute_path("docker", env.get_os("PATH"));
    let gated = gate_lazy(&LazyInputs {
        switch_on: &|| project::opt_in_state(env, cwd, project::HELPER_KEY) == Switch::On,
        config: &|| config::load(env),
        key: &|cfg| Some(keyfile::check_key_file(env, &cfg.key_file, &cfg.key_var)),
        claude: &|| claude::find_claude(env),
        docker_running: &|| {
            docker
                .as_deref()
                .is_some_and(|d| docker_running(d, &docker_env(env)))
        },
    });
    let (cfg, claude) = match gated {
        Ok(passed) => passed,
        Err(reason) => return refuse(&reason),
    };
    let Some(docker) = docker else {
        return refuse("Docker is not running");
    };
    let key = match keyfile::read_key(env, &cfg.key_file, &cfg.key_var) {
        Ok(key) => key,
        Err(e) => return refuse(&format!("key file: {e}")),
    };
    // A signal that came while the gate ran: start nothing.
    if stop.cancelled() {
        return report(&ended(
            Status::Failed,
            flags.mode,
            flags.role,
            "interrupted",
        ));
    }

    // A helper killed with SIGKILL leaves a worker running: end those before a new one starts.
    claude::sweep_stale(env);

    let scope = match parse_scope(&flags.scope) {
        Ok(scope) => scope,
        Err(e) => return refuse(&e),
    };
    let args = JobArgs {
        mode: flags.mode,
        role: flags.role,
        plan_out: flags.plan_out,
        spec: flags.spec.clone(),
        scope,
        mcp_servers: flags.mcp_servers.clone(),
        mcp_tools: flags.mcp_tools.clone(),
        skills: flags.skills.clone(),
        test: flags.test.clone(),
        writes_tests: flags.writes_tests,
        urgent: flags.urgent,
        folder,
        base: flags.base.clone(),
        out: flags.out.clone(),
        inputs: flags.inputs.clone(),
    };
    let engine = ClaudeCodeEngine {
        claude,
        parent: env.clone(),
    };
    let engine = Interruptible {
        inner: &engine,
        stop: Arc::clone(stop),
    };
    let tests = DockerTests {
        docker: docker.clone(),
        env: docker_env(env),
    };
    let http = Endpoints::default();
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    };
    let deps = Deps {
        env,
        engine: &engine,
        tests: &tests,
        http: &http,
        now: &now,
        key: &key,
        docker: &docker,
    };
    report(&run_job(&cfg, &args, &repo, &deps))
}

/// The one JSON line and the exit code of a result.
fn report(result: &JobResult) -> Output {
    Output {
        stdout: format!("{}\n", result.to_json()).into_bytes(),
        code: exit_code(result.status),
        ..Output::default()
    }
}

/// The result of a job that did not start: `unavailable`, or `failed` for an interrupted one.
fn ended(status: Status, mode: Mode, role: Role, reason: &str) -> JobResult {
    JobResult {
        status,
        reason: Some(reason.to_string()),
        engine: "claude-code",
        role,
        endpoint: None,
        model: None,
        connection: None,
        mode,
        worktree: None,
        branch: None,
        commit: None,
        out: None,
        tests: "not-run",
        changed_lines: None,
        attempts: 0,
        tokens: Tokens::default(),
        cost_usd: None,
        cost_basis: "list",
        resets_at: None,
        log: None,
        secs: 0,
    }
}

/// Whether the folder `real` (already resolved) may be given to a worker: the repo that holds it
/// is approved and has the helper on. That goes for every folder, one inside the working repo
/// too: a repo nested in it that nobody approved is not trusted.
fn trusted(env: &Env, real: &Path) -> bool {
    project::opt_in_state(env, real, project::HELPER_KEY) == Switch::On
}

/// The environment `docker` gets: the names in [`DOCKER_VARS`] and nothing else, so no key and no
/// gateway setting.
fn docker_env(parent: &Env) -> Env {
    DOCKER_VARS
        .iter()
        .filter_map(|name| parent.get_os(name).map(|v| (name, v)))
        .fold(Env::default(), |env, (name, v)| env.with_os(name, v))
}

/// Whether `docker info` succeeds inside [`DOCKER_INFO_TIME`].
fn docker_running(docker: &Path, env: &Env) -> bool {
    let mut cmd = Command::new(docker);
    cmd.arg("info")
        .env_clear()
        .envs(env.iter())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    sys::new_session(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let deadline = Instant::now() + DOCKER_INFO_TIME;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                // Not reaped yet, so its group id is still its own.
                sys::kill_group(child.id());
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// What the signal handler thread tells the job.
#[derive(Default)]
struct Interrupt {
    /// The first signal caught, as its number; 0 while none came.
    signal: AtomicI32,
    /// Set by the first signal. The job stops its work when it sees this: the worker through
    /// [`Interruptible`], and (Task 20's cancellation) `run_job` through `Deps`.
    cancel: Arc<AtomicBool>,
}

impl Interrupt {
    fn caught(&self) -> Option<i32> {
        match self.signal.load(Ordering::SeqCst) {
            0 => None,
            sig => Some(sig),
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Catches `SIGINT`, `SIGTERM` and `SIGHUP`. The first signal sets the cancel flag and the job
/// unwinds on its own, cleaning up as it goes. A second signal exits the process at once, as the
/// last resort of a user who will not wait: it skips every cleanup.
fn watch_signals(stop: &Arc<Interrupt>) -> std::io::Result<()> {
    let mut pipe = sys::catch_termination()?;
    let stop = Arc::clone(stop);
    std::thread::spawn(move || {
        let mut byte = [0u8; 1];
        while pipe.read_exact(&mut byte).is_ok() {
            let sig = i32::from(byte[0]);
            if stop.caught().is_some() {
                std::process::exit(128 + sig);
            }
            stop.signal.store(sig, Ordering::SeqCst);
            stop.cancel.store(true, Ordering::SeqCst);
        }
    });
    Ok(())
}

/// An engine whose runs end as soon as a signal has been caught, and which starts none after.
struct Interruptible<'a> {
    inner: &'a dyn Engine,
    stop: Arc<Interrupt>,
}

impl Engine for Interruptible<'_> {
    fn kind(&self) -> EngineKind {
        self.inner.kind()
    }

    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String> {
        if self.stop.cancelled() {
            return Err("the helper was interrupted".to_string());
        }
        let run = self.inner.start(job)?;
        Ok(Box::new(InterruptibleRun {
            inner: run,
            stop: Arc::clone(&self.stop),
        }))
    }
}

struct InterruptibleRun {
    inner: Box<dyn EngineRun>,
    stop: Arc<Interrupt>,
}

impl EngineRun for InterruptibleRun {
    /// Waits in short slices, so that a signal ends the wait within [`SLICE`].
    fn next(&mut self, window: Duration) -> Next {
        let deadline = Instant::now().checked_add(window);
        loop {
            if self.stop.cancelled() {
                // The worker's group ends here; what the run then reports is its exit.
                self.inner.stop();
                return self.inner.next(Duration::ZERO);
            }
            // A window too long to add to the clock never runs out.
            let left = deadline.map_or(Duration::MAX, |d| {
                d.saturating_duration_since(Instant::now())
            });
            match self.inner.next(left.min(SLICE)) {
                Next::Silent if left > SLICE => {}
                other => return other,
            }
        }
    }

    fn stop(&mut self) {
        self.inner.stop();
    }
}
