//! `anthology helper run`: one helper job, from the command line to one line of JSON.
//!
//! ```text
//! anthology helper run --mode write|read --spec FILE --scope PATH[,PATH...]
//!     [--role default|bulk|harder|fallback] [--plan-out] [--mcp SERVER]... [--mcp-tool SERVER/TOOL]...
//!     [--skill NAME]... [--test COMMAND --test-image IMAGE] [--writes-tests] [--urgent]
//!     [--untrusted] [--folder PATH] [--base REF] [--input FILE]...
//! ```
//!
//! stdout is `JobResult::to_json()` and a newline; the exit code is `exit_code(status)` (done 0,
//! failed 1, quota 3, unavailable 4). A usage error exits 2 with the fault and [`USAGE`] on stderr
//! and nothing on stdout. A gate that fails prints an `unavailable` result with its reason and
//! starts nothing. A `read` job's answer is written to `<ah>/helper/out/<run_id>.md`, and the
//! result's `out` field names it: no flag chooses the file.
//!
//! This file reads the world (the switch, the `claude` program, Docker, the config, the key file)
//! and hands it to `anthology_helper::gate`; the job itself is `anthology_helper::run::run_job`.
//!
//! `SIGTERM`, `SIGINT` and `SIGHUP` set a cancel flag (`Arc<AtomicBool>`, [`Interrupt::cancel`]).
//! It goes to `run_job` through `Deps::cancel`: the runner stops the worker and the test run,
//! cleans up its files, worktree and test containers, and ends `failed` with the reason
//! `interrupted` (one stop path; this file wraps nothing). The process never exits from the
//! signal thread while the job runs, except on a second signal, the last resort of a user who
//! will not wait.
//! After the job the exit code is the result's; a result that is not `done` after a signal exits
//! 128 plus the signal, as a shell reports a death by it.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anthology_core::git::find_on_absolute_path;
use anthology_core::{Env, sys};
use anthology_helper::claude::{self, ClaudeCodeEngine};
use anthology_helper::config::{self, Mode, Role};
use anthology_helper::container::{DockerTests, TestSpec, folder_ids};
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
/// How long a repeat signal is taken for a relay of the first and ignored.
const REPEAT_QUIET: Duration = Duration::from_secs(3);
/// How long each `docker` call of the emergency cleanup may take.
const EMERGENCY_DOCKER: Duration = Duration::from_secs(5);
/// The reason for a job that asks for a folder this version cannot trust.
const UNTRUSTED: &str = "untrusted folders are not supported yet";
/// Printed after the fault of every usage error of `run`: every flag it takes.
const USAGE: &str =
    "usage: anthology helper run --mode write|read --spec FILE --scope PATH[,PATH...]
    [--role default|bulk|harder|fallback] [--plan-out] [--mcp SERVER]... [--mcp-tool SERVER/TOOL]...
    [--skill NAME]... [--test COMMAND --test-image IMAGE] [--writes-tests] [--urgent]
    [--untrusted] [--folder PATH] [--base REF] [--input FILE]...
  --folder PATH is for read jobs; a write job runs on the current repo.
  A read job's answer is written to <ah>/helper/out/<run_id>.md; the result's `out` field names it.
  One line of JSON on stdout. Exit: done 0, failed 1, usage error 2, quota 3, unavailable 4.
";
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
        Err(message) => return usage_error(&message),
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

/// Exit 2: the fault, then the flags of `run`.
fn usage_error(message: &str) -> Output {
    Output {
        stderr: format!("anthology: {message}\n{USAGE}").into_bytes(),
        code: 2,
        ..Output::default()
    }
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
            // A caller never picks where the model's text lands: the answer of a read job goes to
            // a file of the helper's own and the result names it.
            Long("out") => {
                return Err(
                    "--out is not a flag of run: a read job's answer is written to \
                     <ah>/helper/out/<run_id>.md, and its path is in the result's `out` field"
                        .to_string(),
                );
            }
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
    // A write job's worktree is cut from the repo the command runs in: `--folder` would be
    // taken and ignored.
    if f.mode == Mode::Write && f.folder.is_some() {
        return Err("write jobs run on the current repo; drop --folder".to_string());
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
    if stop.canceled() {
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
        inputs: flags.inputs.clone(),
    };
    let engine = ClaudeCodeEngine {
        claude,
        parent: env.clone(),
    };
    if let Ok(mut known) = stop.emergency.lock() {
        *known = Some(Emergency {
            env: env.clone(),
            docker: docker.clone(),
            docker_env: docker_env(env),
        });
    }
    let tests = DockerTests {
        docker: docker.clone(),
        env: docker_env(env),
        ids: folder_ids,
    };
    let http = endpoints(env);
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
        cancel: Some(Arc::clone(&stop.cancel)),
    };
    report(&run_job(&cfg, &args, &repo, &deps))
}

/// The proxy of this process, as setup and connections read it: `HTTPS_PROXY`, else
/// `https_proxy`; `None` when both are unset or empty. The URL may hold credentials, so nothing
/// here prints it.
fn proxy_of(env: &Env) -> Option<String> {
    ["HTTPS_PROXY", "https_proxy"]
        .into_iter()
        .filter_map(|name| env.get(name))
        .find(|value| !value.is_empty())
        .map(str::to_string)
}

/// The URLs and the proxy of the calls a job makes (the Go usage meter).
fn endpoints(env: &Env) -> Endpoints {
    Endpoints {
        proxy: proxy_of(env),
        ..Endpoints::default()
    }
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
        on_quota: None,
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
    /// Set by the first signal. `run_job` gets it through `Deps::cancel` and stops the worker and
    /// the test run, cleans up and ends `failed` with the reason `interrupted`.
    cancel: Arc<AtomicBool>,
    /// What a late repeat signal needs to clean up with; `None` until the gate has passed.
    emergency: Mutex<Option<Emergency>>,
}

/// What [`emergency_cleanup`] needs to find a run's leftovers and its test containers.
#[derive(Clone)]
struct Emergency {
    env: Env,
    docker: PathBuf,
    docker_env: Env,
}

impl Interrupt {
    fn caught(&self) -> Option<i32> {
        match self.signal.load(Ordering::SeqCst) {
            0 => None,
            sig => Some(sig),
        }
    }

    fn canceled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

/// Catches `SIGINT`, `SIGTERM` and `SIGHUP`. The first signal sets the cancel flag and the job
/// unwinds on its own, cleaning up as it goes. Signals that follow within [`REPEAT_QUIET`] are
/// ignored: a relay (npm, make) or a closing terminal sends the same stop twice. A later one is
/// the last resort of a user who will not wait: [`emergency_cleanup`] ends what is running, then
/// the process exits.
fn watch_signals(stop: &Arc<Interrupt>) -> std::io::Result<()> {
    let mut pipe = sys::catch_termination()?;
    let stop = Arc::clone(stop);
    std::thread::spawn(move || {
        let mut byte = [0u8; 1];
        let mut first: Option<Instant> = None;
        while pipe.read_exact(&mut byte).is_ok() {
            let sig = i32::from(byte[0]);
            match first {
                None => {
                    first = Some(Instant::now());
                    stop.signal.store(sig, Ordering::SeqCst);
                    stop.cancel.store(true, Ordering::SeqCst);
                }
                Some(at) if at.elapsed() < REPEAT_QUIET => {}
                Some(_) => {
                    emergency_cleanup(&stop);
                    std::process::exit(128 + sig);
                }
            }
        }
    });
    Ok(())
}

/// The part of a run folder's name that holds the process id of the helper that made it:
/// `<yyyymmddThhmmss>-<pid>-<4 hex digits>`.
fn run_of(name: &str, pid: u32) -> bool {
    let parts: Vec<&str> = name.split('-').collect();
    parts.len() == 3
        && parts[1] == pid.to_string()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The minimum safe cleanup before a process exits with work in progress: for each run folder
/// that this process made, end the worker's process group (the record is the worker's own, and a
/// worker of ours that is not reaped yet keeps its group id), kill the run's test containers by
/// label, and delete the key helper, the settings, the MCP subset, the test wrapper, the worker
/// record and the input copies. Every wait is bounded and every error is ignored. Where the gate
/// has not passed, nothing is known and nothing is done.
fn emergency_cleanup(stop: &Interrupt) {
    let Some(known) = stop.emergency.lock().ok().and_then(|g| g.clone()) else {
        return;
    };
    let helper = config::helper_dir(&known.env);
    let Ok(runs) = std::fs::read_dir(helper.join("runs")) else {
        return;
    };
    let pid = std::process::id();
    for entry in runs.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if run_of(&name, pid) {
            end_run(&known, &helper, &name, &entry.path());
        }
    }
}

/// The worker group in a full record (`<pgid> <worker start> <helper pid> <helper start>`), only
/// when the helper is this process and the group's leader started when the record says: a
/// folder left by an earlier process that had the same number, or a number the system has given
/// to something else since, is never signaled. A record that holds only the group (the helper has
/// not finished writing it) is not trusted either.
fn recorded_group(text: &str) -> Option<u32> {
    use anthology_helper::pgid::process_start_epoch;
    let nums: Vec<u64> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [group, worker_start, helper, helper_start] = nums[..] else {
        return None;
    };
    let (group, helper) = (u32::try_from(group).ok()?, u32::try_from(helper).ok()?);
    let me = std::process::id();
    let same_moment = |a: u64, b: u64| a.abs_diff(b) <= 2;
    let ours =
        helper == me && process_start_epoch(me).is_some_and(|s| same_moment(s, helper_start));
    let leader = process_start_epoch(group).is_some_and(|s| same_moment(s, worker_start));
    (ours && leader && group > 1).then_some(group)
}

fn end_run(known: &Emergency, helper: &Path, id: &str, dir: &Path) {
    let record = dir.join(anthology_helper::pgid::RECORD);
    let group = std::fs::read_to_string(&record)
        .ok()
        .and_then(|t| recorded_group(&t));
    if let Some(group) = group {
        // What the worker started leaves its group (a Bash tool shell has one of its own).
        let below = anthology_helper::pgid::groups_below(group);
        sys::kill_group(group);
        for g in below {
            sys::kill_group(g);
        }
    }
    let label = format!("label=anthology-helper-run={id}");
    let listed = docker_call(
        &known.docker,
        &known.docker_env,
        &["ps", "-q", "--filter", &label],
        EMERGENCY_DOCKER,
    );
    let text = String::from_utf8_lossy(&listed.unwrap_or_default()).into_owned();
    let ids: Vec<&str> = text
        .split_whitespace()
        .filter(|i| i.bytes().all(|b| b.is_ascii_hexdigit()))
        .collect();
    if !ids.is_empty() {
        let mut args = vec!["kill"];
        args.extend(ids);
        let _ = docker_call(&known.docker, &known.docker_env, &args, EMERGENCY_DOCKER);
    }
    for name in [
        "settings.json",
        "mcp.json",
        "run-tests",
        anthology_helper::pgid::RECORD,
    ] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let _ = std::fs::remove_file(helper.join("keyhelpers").join(format!("{id}.sh")));
    let _ = std::fs::remove_dir_all(helper.join("inputs").join(id));
}

/// `docker <args>`: its output when it succeeds inside `limit`; `None` when it fails, cannot
/// start or runs out of time (its group is then ended).
fn docker_call(docker: &Path, env: &Env, args: &[&str], limit: Duration) -> Option<Vec<u8>> {
    let (mut reader, writer) = std::io::pipe().ok()?;
    let mut cmd = Command::new(docker);
    cmd.args(args)
        .env_clear()
        .envs(env.iter())
        .stdin(Stdio::null())
        .stdout(writer)
        .stderr(Stdio::null());
    sys::new_session(&mut cmd);
    let spawned = cmd.spawn();
    // The pipe ends when the child's copies close: ours must go first.
    drop(cmd);
    let mut child = spawned.ok()?;
    let read = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = reader.read_to_end(&mut out);
        out
    });
    let deadline = Instant::now() + limit;
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                // Not reaped yet, so its group id is still its own.
                sys::kill_group(child.id());
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = read.join().unwrap_or_default();
    ok.then_some(out)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;
    use std::process::Child;

    use anthology_helper::pgid::process_start_epoch;

    use super::*;

    /// A `sleep` in a session of its own, as a worker is.
    fn worker() -> Child {
        let mut cmd = Command::new("sleep");
        cmd.arg("300").stdin(Stdio::null());
        sys::new_session(&mut cmd);
        cmd.spawn().expect("start sleep")
    }

    /// A run folder of this process with a key helper, settings and an input copy, and an
    /// `Interrupt` that knows where to look. `helper_pid` is the pid the worker record names.
    fn world(home: &Path, worker: &Child, helper_pid: u32) -> (Interrupt, PathBuf, String) {
        let env = Env::default().with_os("HOME", home);
        let helper = config::helper_dir(&env);
        let id = format!("20261206T000000-{}-abcd", std::process::id());
        let dir = helper.join("runs").join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(helper.join("keyhelpers")).unwrap();
        std::fs::create_dir_all(helper.join("inputs").join(&id)).unwrap();
        for file in [
            dir.join("settings.json"),
            dir.join("run-tests"),
            helper.join("keyhelpers").join(format!("{id}.sh")),
            helper.join("inputs").join(&id).join("note.txt"),
        ] {
            std::fs::write(file, "x").unwrap();
        }
        let group = worker.id();
        let record = format!(
            "{group} {} {helper_pid} {}\n",
            process_start_epoch(group).expect("worker start"),
            process_start_epoch(helper_pid).unwrap_or(0)
        );
        std::fs::write(dir.join(anthology_helper::pgid::RECORD), record).unwrap();
        let stop = Interrupt::default();
        *stop.emergency.lock().unwrap() = Some(Emergency {
            env,
            docker: PathBuf::from("/nonexistent/docker"),
            docker_env: Env::default(),
        });
        (stop, helper, id)
    }

    #[test]
    fn the_emergency_cleanup_ends_the_worker_and_deletes_the_run_files() {
        let home = tempfile::tempdir().unwrap();
        let mut sleeper = worker();
        let (stop, helper, id) = world(home.path(), &sleeper, std::process::id());
        emergency_cleanup(&stop);
        let status = sleeper.wait().unwrap();
        assert_eq!(status.signal(), Some(9), "the worker was killed");
        let dir = helper.join("runs").join(&id);
        assert!(!dir.join("settings.json").exists());
        assert!(!dir.join("run-tests").exists());
        assert!(!dir.join(anthology_helper::pgid::RECORD).exists());
        assert!(!helper.join("keyhelpers").join(format!("{id}.sh")).exists());
        assert!(!helper.join("inputs").join(&id).exists());
    }

    #[test]
    fn a_record_of_another_helper_is_not_signaled() {
        let home = tempfile::tempdir().unwrap();
        let mut sleeper = worker();
        // The record names another process as the helper: the group is not ours to end.
        let (stop, _helper, _id) = world(home.path(), &sleeper, 1);
        emergency_cleanup(&stop);
        assert!(
            sleeper.try_wait().unwrap().is_none(),
            "the group was left alone"
        );
        sleeper.kill().unwrap();
        let _ = sleeper.wait();
    }

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_usage_names_every_flag_that_run_takes() {
        // The flags the usage must list, each given to `parse` so that the list is the real one.
        let every = [
            "--mode",
            "read",
            "--spec",
            "s.md",
            "--scope",
            "src",
            "--role",
            "bulk",
            "--plan-out",
            "--mcp",
            "srv",
            "--mcp-tool",
            "srv/tool",
            "--skill",
            "name",
            "--test",
            "make",
            "--test-image",
            "img",
            "--writes-tests",
            "--urgent",
            "--untrusted",
            "--folder",
            "dir",
            "--base",
            "main",
            "--input",
            "in.txt",
        ];
        assert!(parse(&os(&every)).is_ok());
        for flag in every.iter().filter(|a| a.starts_with("--")) {
            assert!(USAGE.contains(flag), "the usage does not list {flag}");
        }
        assert!(!USAGE.contains("--out FILE"));
        assert!(USAGE.contains("`out` field"));
    }

    #[test]
    fn a_read_job_needs_no_output_flag_and_out_is_refused() {
        let base = ["--mode", "read", "--spec", "s.md", "--scope", "src"];
        assert!(parse(&os(&base)).is_ok());
        let with_out: Vec<&str> = base.iter().copied().chain(["--out", "x.md"]).collect();
        let err = parse(&os(&with_out)).err().expect("--out is refused");
        assert!(err.contains("result's `out` field"), "{err}");
    }

    #[test]
    fn a_write_job_takes_no_folder() {
        let args = [
            "--mode", "write", "--spec", "s.md", "--scope", "src", "--folder", "x",
        ];
        let err = parse(&os(&args)).err().expect("--folder is refused");
        assert_eq!(err, "write jobs run on the current repo; drop --folder");
    }

    #[test]
    fn a_usage_error_prints_the_fault_and_the_flags_of_run() {
        let out = usage_error("--mode is required (write or read)");
        assert_eq!(out.code, 2);
        assert!(out.stdout.is_empty());
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(text.starts_with("anthology: --mode is required (write or read)\n"));
        assert!(text.contains("usage: anthology helper run --mode write|read --spec FILE"));
    }

    #[test]
    fn the_proxy_comes_from_the_process_env() {
        let url = "http://user:pw@proxy.invalid:3128";
        assert_eq!(
            endpoints(&Env::default().with("HTTPS_PROXY", url))
                .proxy
                .as_deref(),
            Some(url)
        );
        assert_eq!(
            endpoints(&Env::default().with("https_proxy", url))
                .proxy
                .as_deref(),
            Some(url)
        );
        // An empty upper-case variable gives way to the lower-case one, as in setup.
        let both = Env::default()
            .with("HTTPS_PROXY", "")
            .with("https_proxy", url);
        assert_eq!(endpoints(&both).proxy.as_deref(), Some(url));
        assert_eq!(endpoints(&Env::default()).proxy, None);
        let shown = format!("{:?}", endpoints(&Env::default().with("HTTPS_PROXY", url)));
        assert!(!shown.contains("pw"), "{shown}");
    }

    #[test]
    fn nothing_is_done_before_the_gate_has_passed() {
        let stop = Interrupt::default();
        // No panic, no wait: there is nothing known to clean.
        emergency_cleanup(&stop);
    }

    #[test]
    fn only_a_folder_of_this_process_is_a_run_of_it() {
        assert!(run_of("20261206T000000-4242-abcd", 4242));
        assert!(!run_of("20261206T000000-4243-abcd", 4242));
        assert!(!run_of("20261206T000000-4242", 4242));
        assert!(!run_of("20261206T000000-4242-ab/../x", 4242));
    }
}
