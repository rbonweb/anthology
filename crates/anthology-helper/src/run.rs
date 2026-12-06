//! The job runner: one job from its inputs to its result, over the failover chain.
//!
//! [`run_job`] checks the role, picks the candidates (each enabled connection that is not marked
//! failed, then the Go `bulk` role for a `default` job), and for each one sets up a folder, starts
//! the engine, drives it to its end and, for a `write` job, checks the diff, runs the tests, gives
//! the worker one retry and commits. It reads no spend and no Go usage to decide anything: they
//! are written for the report and never read here.
//!
//! The key helper, the run settings, the MCP subset and the test wrapper are deleted on every way
//! out, a panic included ([`Cleanup`]).

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anthology_core::git::{Git, TimedGit};
use anthology_core::sys::fd_path;
use anthology_core::{Env, fsx};
use anthology_pycompat::json::{self, DumpOpts, Int, Map, Value};

use crate::attempt::{AttemptEnd, Expect, Windows, drive};
use crate::brief::brief;
use crate::claude::EXPECTED_API_KEY_SOURCE;
use crate::commit::{commit, commit_title};
use crate::config::{
    Connection, HelperConfig, Mode, QuotaBehavior, Role, RoleSpec, helper_dir, model_id,
};
use crate::container::{TestRunner, TestSpec};
use crate::engine::{Engine, EngineJob, EngineRun, Filter, Next};
use crate::failover::{Failure, iso_utc};
use crate::filter::{self, FilterInput};
use crate::http::{Endpoints, go_usage};
use crate::keyfile::{Secret, key_dir};
use crate::mcp::{self, McpTool};
use crate::pairing::{Endpoint, check_pair};
use crate::record::{self, Entry, Outcome};
use crate::result::{JobResult, Status};
use crate::scope::{self, Scope, Violation};
use crate::store::Tokens;
use crate::worktree::{SAFE_CONFIG, Worktree, git_env};
use crate::{scripts, spend, status, worktree};

/// The most bytes of a read job's answer.
const MAX_ANSWER_BYTES: usize = 1 << 20;
/// The most bytes of a spec file.
const MAX_SPEC_BYTES: u64 = 1 << 20;
/// How many violations a reason names before it counts the rest.
const SHOWN_VIOLATIONS: usize = 5;
/// The most characters of a worker's own text that a reason keeps.
const WORKER_TEXT_CHARS: usize = 200;
/// How long one `docker ps` or `docker kill` of ours may take.
const DOCKER_CALL: Duration = Duration::from_secs(20);
/// How long the output of a `docker` call that has ended is waited for.
const DOCKER_READ: Duration = Duration::from_secs(5);
/// How often a wait for the worker looks at the cancel flag.
const CANCEL_POLL: Duration = Duration::from_millis(100);

/// Why a `docker` call of ours gave no answer.
enum DockerError {
    /// The program could not be started: no container can have been started through it.
    NotStarted(String),
    /// It started and failed, ran too long, or its output did not come.
    Failed(String),
}

impl std::fmt::Display for DockerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DockerError::NotStarted(e) => write!(f, "cannot start docker: {e}"),
            DockerError::Failed(e) => f.write_str(e),
        }
    }
}

/// A running worker that is stopped as soon as the cancel flag is set: its waits are cut into
/// short turns, and the flag is read between them. The window the caller gave still counts as a
/// whole, so the start and stall times mean what they did.
struct Watched<'r> {
    inner: &'r mut dyn EngineRun,
    cancel: &'r AtomicBool,
}

impl EngineRun for Watched<'_> {
    fn next(&mut self, window: Duration) -> Next {
        let end = Instant::now().checked_add(window);
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                self.inner.stop();
                // The worker was stopped from outside: the run ends with no result, as a kill does.
                return Next::Ended(-15);
            }
            let left = end.map_or(CANCEL_POLL, |e| e.saturating_duration_since(Instant::now()));
            match self.inner.next(left.min(CANCEL_POLL)) {
                Next::Silent if end.is_none_or(|e| Instant::now() < e) => {}
                other => return other,
            }
        }
    }

    fn stop(&mut self) {
        self.inner.stop();
    }
}

/// What a job is asked to do.
#[derive(Clone, Debug)]
pub struct JobArgs {
    pub mode: Mode,
    pub role: Role,
    pub plan_out: bool,
    /// The spec file: the brief's body, and the source of the commit title.
    pub spec: PathBuf,
    pub scope: Scope,
    /// MCP servers the job may see, by name in the user's own Claude Code config.
    pub mcp_servers: Vec<String>,
    /// The MCP tools the worker may call.
    pub mcp_tools: Vec<McpTool>,
    pub skills: Vec<String>,
    /// The test command and its image; a `write` job without one is committed on the diff checks.
    pub test: Option<TestSpec>,
    pub writes_tests: bool,
    /// The caller will not wait for a quota reset: a `quota` result says `on_quota: sonnet`,
    /// whatever the config says.
    pub urgent: bool,
    /// The folder a `read` job reads; the repo when `None`. A `write` job runs on the repo.
    pub folder: Option<PathBuf>,
    /// The ref a `write` job's worktree is cut from.
    pub base: String,
    /// Extra files the job may read. Each is copied to `<ah>/helper/inputs/<run_id>/`.
    pub inputs: Vec<PathBuf>,
}

/// What a job runs with.
pub struct Deps<'a> {
    pub env: &'a Env,
    pub engine: &'a dyn Engine,
    pub tests: &'a dyn TestRunner,
    pub http: &'a Endpoints,
    /// The clock, in epoch seconds.
    pub now: &'a dyn Fn() -> i64,
    pub key: &'a Secret,
    pub docker: &'a Path,
    /// Set by the command on a stop signal. The runner starts nothing new once it is set, stops
    /// the worker and the test run, cleans up as on any other end, and ends `failed` with the
    /// reason `interrupted` and no record entry.
    pub cancel: Option<Arc<AtomicBool>>,
}

/// Why a job ended before it was done.
struct Stop {
    status: Status,
    reason: String,
    resets_at: Option<String>,
}

impl Stop {
    fn new(status: Status, reason: impl Into<String>) -> Stop {
        Stop {
            status,
            reason: reason.into(),
            resets_at: None,
        }
    }

    fn unavailable(reason: impl Into<String>) -> Stop {
        Stop::new(Status::Unavailable, reason)
    }

    fn failed(reason: impl Into<String>) -> Stop {
        Stop::new(Status::Failed, reason)
    }
}

type Step<T> = Result<T, Stop>;

/// Deletes what a run must not leave behind, when it is dropped: on a normal end, an early
/// return and a panic alike. A path is added before the file is written.
#[derive(Default)]
struct Cleanup {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        for file in &self.files {
            let _ = fs::remove_file(file);
        }
        for dir in &self.dirs {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// One thing to try: a role's spec, on one connection when it runs on the Console.
struct Candidate {
    role: Role,
    spec: RoleSpec,
    conn: Option<Connection>,
}

impl Candidate {
    fn model_id(&self) -> String {
        model_id(&self.spec, self.conn.as_ref())
    }
}

/// What a candidate came to.
enum Flow {
    /// The job is done.
    Done,
    /// This candidate is no good: try the next one.
    Next,
}

/// Runs one job. The result says what happened; this never panics on a failed step, and it never
/// reads the spend or the Go usage to decide anything.
pub fn run_job(cfg: &HelperConfig, args: &JobArgs, repo: &Path, deps: &Deps) -> JobResult {
    let mut run = Run::new(cfg, args, repo, deps);
    let ended = run.go();
    run.finish(ended)
}

struct Run<'a, 'd> {
    cfg: &'a HelperConfig,
    args: &'a JobArgs,
    repo: &'a Path,
    deps: &'a Deps<'d>,
    started: i64,
    run_id: String,
    run_dir: PathBuf,
    files: Cleanup,
    key_helper: PathBuf,
    /// The MCP servers the job may see. The engine deletes `mcp.json` when a worker ends, so the
    /// file is written again for every start.
    mcp_subset: Option<Map>,
    /// The inputs as real paths, checked against the private folders.
    input_sources: Vec<PathBuf>,
    inputs_dir: Option<PathBuf>,
    input_files: Vec<PathBuf>,
    spec_text: String,
    /// The folder a `read` job reads.
    read_folder: PathBuf,
    /// The current worktree, until the job is done or the next candidate starts.
    wt: Option<Worktree>,
    /// What the worktree's `.git` file held when git made it. The worker and the test container
    /// can write that file, and git run in the folder would follow a changed one to a git
    /// directory (with hooks, a filter, `core.fsmonitor`) the worker made: the file is compared
    /// before every git call in the folder.
    git_pointer: Vec<u8>,
    /// Whether a `run-tests` wrapper was written, so a worker may have started test containers.
    wrapper_written: bool,
    /// Worktrees that could not be removed.
    leftovers: Vec<PathBuf>,
    /// Facts the result's reason carries on a done job.
    notes: Vec<String>,
    /// The job ended because the cancel flag was set.
    interrupted: bool,
    res: JobResult,
    /// Cost of each console run, by connection, for the spend store.
    spend: Vec<(String, f64)>,
    went_to_go: bool,
    retried: bool,
    down_seen: bool,
    /// An auth or access failure was seen (a Console 401 or 403, a Go 401).
    refused: bool,
    /// The earliest quota reset time any connection gave.
    earliest_reset: Option<String>,
}

impl<'a, 'd> Run<'a, 'd> {
    fn new(cfg: &'a HelperConfig, args: &'a JobArgs, repo: &'a Path, deps: &'a Deps<'d>) -> Self {
        let started = (deps.now)();
        let run_id = worktree::new_run_id(started, std::process::id());
        let run_dir = helper_dir(deps.env).join("runs").join(&run_id);
        let res = JobResult {
            status: Status::Unavailable,
            reason: None,
            engine: "claude-code",
            role: args.role,
            endpoint: None,
            model: None,
            connection: None,
            mode: args.mode,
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
        };
        Run {
            cfg,
            args,
            repo,
            deps,
            started,
            run_id,
            run_dir,
            files: Cleanup::default(),
            key_helper: PathBuf::new(),
            mcp_subset: None,
            input_sources: Vec::new(),
            inputs_dir: None,
            input_files: Vec::new(),
            spec_text: String::new(),
            read_folder: repo.to_path_buf(),
            wt: None,
            git_pointer: Vec::new(),
            wrapper_written: false,
            leftovers: Vec::new(),
            notes: Vec::new(),
            interrupted: false,
            res,
            spend: Vec::new(),
            went_to_go: false,
            retried: false,
            down_seen: false,
            refused: false,
            earliest_reset: None,
        }
    }

    fn env(&self) -> &Env {
        self.deps.env
    }

    fn cancel_set(&self) -> bool {
        self.deps
            .cancel
            .as_deref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
    }

    /// Ends the job when the cancel flag is set. Called before each phase: nothing new starts
    /// once the flag is set.
    fn check_cancel(&mut self) -> Step<()> {
        if self.cancel_set() {
            self.interrupted = true;
            return Err(Stop::failed("interrupted"));
        }
        Ok(())
    }

    /// Every step of the job. `Ok` means it is done.
    fn go(&mut self) -> Step<()> {
        self.check_cancel()?;
        let spec = self.check_role()?;
        self.spec_text = self.read_spec()?;
        // The commit title comes from the spec: no worker runs for a job that cannot be committed.
        if self.args.mode == Mode::Write && commit_title(&self.spec_text).is_none() {
            return Err(Stop::failed(
                "the spec has no text to make a commit title from",
            ));
        }
        self.check_inputs()?;
        if self.args.mode == Mode::Read {
            self.check_read_job()?;
        }
        // A quota mark whose reset time has passed is cleared before the chain is made. A mark that
        // cannot be cleared stays: the connection is skipped, as a mark with no end is.
        let _ = status::clear_expired(self.env(), (self.deps.now)());
        let candidates = self.candidates(&spec);
        if candidates.is_empty() {
            let ids = self.marked_connections();
            if !ids.is_empty() {
                return Err(Stop::unavailable(format!(
                    "all connections marked failed: {}; run anthology helper connections check",
                    ids.join(", ")
                )));
            }
        }
        self.prepare()?;
        let mut number = 0;
        for cand in candidates {
            // Before each candidate: nothing new starts once the flag is set.
            self.check_cancel()?;
            number += 1;
            if let Flow::Done = self.attempt(&cand, number)? {
                return Ok(());
            }
        }
        // A key or a model access that was refused needs the user, not time: unavailable.
        if self.refused {
            return Err(Stop::unavailable(
                "the key or its model access was refused (auth or access) and no other connection could run the job",
            ));
        }
        if self.down_seen {
            return Err(Stop::unavailable(
                "no service on the failover chain answered",
            ));
        }
        let mut stop = Stop::new(Status::Quota, "credit");
        stop.resets_at = self.earliest_reset.take();
        Err(stop)
    }

    /// Step 1: the role is allowed, set up and a valid pair.
    fn check_role(&mut self) -> Step<RoleSpec> {
        let role = self.args.role;
        if role == Role::Fallback && !self.args.plan_out {
            return Err(Stop::unavailable("the fallback role needs --plan-out"));
        }
        let Some(spec) = self.cfg.roles.get(&role) else {
            return Err(Stop::unavailable(format!(
                "the {} role is not configured",
                role.name()
            )));
        };
        self.res.engine = spec.engine.name();
        check_pair(spec.endpoint, &spec.model).map_err(|e| Stop::unavailable(e.to_string()))?;
        Ok(spec.clone())
    }

    /// The real path of a file the job is given (the spec, an input), refused when it lies in the
    /// key folder or in the helper's own folder: what the spec holds goes to the model, and an
    /// input is copied where the worker can read it. A folder can have two real names (a macOS
    /// firmlink: `/System/Volumes/Data/Users/<u>/...` is `/Users/<u>/...`), and the system
    /// resolves neither to the other, so the path is also refused when it names `.config` and then
    /// `anthology-helper`, and when it or a folder above it is the same folder (device and inode)
    /// as a private one.
    fn real_path(&self, what: &str, given: &Path) -> Step<PathBuf> {
        let real = fs::canonicalize(given).map_err(|e| {
            Stop::unavailable(format!("cannot read the {what} {}: {e}", given.display()))
        })?;
        if self.is_private(&real) {
            return Err(Stop::unavailable(format!(
                "the {what} {} lies in a private folder of the helper",
                given.display()
            )));
        }
        Ok(real)
    }

    /// What no job may read: see [`Private`].
    fn private(&self) -> Private {
        Private::new(self.env())
    }

    fn is_private(&self, real: &Path) -> bool {
        self.private().is_private(real)
    }

    fn holds_private(&self, real: &Path) -> bool {
        self.private().holds_private(real)
    }

    /// Opens the real path `real` of the spec or an input once ([`Private::open`]); the caller
    /// reads from the file it gets, so a path that is swapped after the check on `real` is never
    /// read.
    fn open_checked(&self, what: &str, real: &Path, given: &Path) -> Step<File> {
        self.private().open(real).map_err(|e| match e {
            Refused::Private => Stop::unavailable(format!(
                "the {what} {} lies in a private folder of the helper",
                given.display()
            )),
            Refused::Io(e) => {
                Stop::unavailable(format!("cannot read the {what} {}: {e}", given.display()))
            }
        })
    }

    /// The inputs, as real paths: each a regular file outside the private folders.
    fn check_inputs(&mut self) -> Step<()> {
        for given in &self.args.inputs {
            let is_file = fs::symlink_metadata(given).is_ok_and(|m| m.file_type().is_file());
            let real = self.real_path("input", given)?;
            if !is_file {
                return Err(Stop::unavailable(format!(
                    "input {} is not a regular file",
                    given.display()
                )));
            }
            // The same check on the opened file now, so a refused input ends the job before any
            // folder is made; the copy checks again on the file it reads.
            self.open_checked("input", &real, given)?;
            self.input_sources.push(real);
        }
        Ok(())
    }

    fn read_spec(&self) -> Step<String> {
        let given = &self.args.spec;
        let real = self.real_path("spec", given)?;
        let unreadable = |why: &str| {
            Stop::unavailable(format!("cannot read the spec {}: {why}", given.display()))
        };
        let file = self.open_checked("spec", &real, given)?;
        let meta = file.metadata().map_err(|e| unreadable(&e.to_string()))?;
        if !meta.is_file() {
            return Err(unreadable("it is not a file"));
        }
        if meta.len() > MAX_SPEC_BYTES {
            return Err(unreadable("it is over 1 MiB"));
        }
        // The size can change after the stat: the read itself is capped.
        let mut text = String::new();
        file.take(MAX_SPEC_BYTES + 1)
            .read_to_string(&mut text)
            .map_err(|e| unreadable(&e.to_string()))?;
        if text.len() as u64 > MAX_SPEC_BYTES {
            return Err(unreadable("it is over 1 MiB"));
        }
        Ok(text)
    }

    /// Step 2: a read job's folder is a folder outside the private folders, no scope entry is or
    /// holds one, and the scope fits the limit. The worker gets the folder as the system resolves
    /// it.
    fn check_read_job(&mut self) -> Step<()> {
        let given = self.args.folder.as_deref().unwrap_or(self.repo);
        let Some(real) = fs::canonicalize(given).ok().filter(|p| p.is_dir()) else {
            return Err(Stop::unavailable("the folder to read is not a folder"));
        };
        // The worker may read the whole folder, whatever the scope says: a folder that is, or
        // holds, a private one is a way in.
        if self.is_private(&real) || self.holds_private(&real) {
            return Err(Stop::unavailable(
                "the folder to read lies in or holds a private folder of the helper",
            ));
        }
        for entry in self.args.scope.entries() {
            // An entry that is not there counts for nothing; one that is, is judged as it resolves.
            let Ok(path) = fs::canonicalize(real.join(entry)) else {
                continue;
            };
            if self.is_private(&path) || self.holds_private(&path) {
                return Err(Stop::unavailable(format!(
                    "the scope entry {entry} lies in or holds a private folder of the helper"
                )));
            }
        }
        self.read_folder = real;
        let limit = self.cfg.read_limit_bytes;
        match scope::text_size(&self.read_folder, &self.args.scope, limit) {
            Ok(size) if size > limit => Err(Stop::unavailable(format!(
                "scope is over the read limit ({limit} bytes); split the job"
            ))),
            Ok(_) => Ok(()),
            Err(e) => Err(Stop::unavailable(format!("cannot size the scope: {e}"))),
        }
    }

    /// The run folder, the key helper, the MCP subset and the input copies. All of it is deleted
    /// when the run ends, except the run folder with its log and brief.
    fn prepare(&mut self) -> Step<()> {
        let env = self.deps.env;
        let runs = helper_dir(env).join("runs");
        let private = |why: &str, e: std::io::Error| {
            Stop::unavailable(format!("cannot create the run folder ({why}): {e}"))
        };
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&runs)
            .map_err(|e| private("runs", e))?;
        // A new folder is the proof that the run id is not taken.
        let mut tries = 0;
        loop {
            self.run_dir = runs.join(&self.run_id);
            match DirBuilder::new().mode(0o700).create(&self.run_dir) {
                Ok(()) => break,
                Err(e) if e.kind() == ErrorKind::AlreadyExists && tries < 8 => {
                    tries += 1;
                    self.run_id = worktree::new_run_id(self.started, std::process::id());
                }
                Err(e) => return Err(private("run", e)),
            }
        }
        fs::set_permissions(&self.run_dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| private("mode", e))?;
        for name in ["settings.json", "mcp.json", "run-tests"] {
            self.files.files.push(self.run_dir.join(name));
        }

        let key_path = key_dir(env).join(&self.cfg.key_file);
        self.key_helper =
            scripts::write_key_helper(env, &self.run_id, &key_path, &self.cfg.key_var)
                .map_err(|e| Stop::unavailable(format!("cannot write the key helper: {e}")))?;
        self.files.files.push(self.key_helper.clone());

        if !self.args.mcp_servers.is_empty() {
            self.mcp_subset = Some(self.read_mcp_subset()?);
        }
        if !self.input_sources.is_empty() {
            self.copy_inputs()?;
        }
        Ok(())
    }

    fn read_mcp_subset(&self) -> Step<Map> {
        let path = mcp::claude_json_path(self.env());
        let unreadable =
            |why: String| Stop::unavailable(format!("cannot read the MCP config: {why}"));
        let bytes = fs::read(&path).map_err(|e| unreadable(e.to_string()))?;
        let doc =
            json::loads(&String::from_utf8_lossy(&bytes)).map_err(|e| unreadable(e.py_str("")))?;
        mcp::subset(&doc, self.repo, &self.args.mcp_servers).map_err(Stop::unavailable)
    }

    /// Copies each input file to `<ah>/helper/inputs/<run_id>/`: outside the run folder, which the
    /// worker may not read.
    fn copy_inputs(&mut self) -> Step<()> {
        let dir = helper_dir(self.env()).join("inputs").join(&self.run_id);
        let fail = |what: &str, e: std::io::Error| {
            Stop::unavailable(format!("cannot copy the inputs ({what}): {e}"))
        };
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|e| fail("folder", e))?;
        self.files.dirs.push(dir.clone());
        let sources = self.input_sources.clone();
        for (i, source) in sources.iter().enumerate() {
            let name: String = source
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            let name = name.trim_start_matches('.');
            let mut target = dir.join(if name.is_empty() { "input" } else { name });
            if target.exists() {
                target = dir.join(format!("{}-{name}", i + 1));
            }
            // The copy is read from the file that was checked, not from the name again.
            let mut from = self.open_checked("input", source, source)?;
            if !from.metadata().is_ok_and(|m| m.is_file()) {
                return Err(Stop::unavailable(format!(
                    "input {} is not a regular file",
                    source.display()
                )));
            }
            let mut to = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&target)
                .map_err(|e| fail("file", e))?;
            std::io::copy(&mut from, &mut to).map_err(|e| fail("file", e))?;
            self.input_files.push(target);
        }
        self.inputs_dir = Some(dir);
        Ok(())
    }

    /// Step 3: each enabled connection that is not marked failed, in list order; then, for a
    /// `default` job, the `bulk` role. `harder` and `bulk` jobs have only their own role.
    fn candidates(&self, spec: &RoleSpec) -> Vec<Candidate> {
        let marked = status::failed(self.env());
        let for_role = |role: Role, spec: &RoleSpec| -> Vec<Candidate> {
            match spec.endpoint {
                Endpoint::Console => self
                    .cfg
                    .connections
                    .iter()
                    .filter(|c| c.enabled && !marked.contains_key(&c.id))
                    .map(|c| Candidate {
                        role,
                        spec: spec.clone(),
                        conn: Some(c.clone()),
                    })
                    .collect(),
                Endpoint::Go => vec![Candidate {
                    role,
                    spec: spec.clone(),
                    conn: None,
                }],
            }
        };
        let mut all = for_role(self.args.role, spec);
        if self.args.role == Role::Default
            && let Some(bulk) = self.cfg.roles.get(&Role::Bulk)
        {
            all.extend(for_role(Role::Bulk, bulk));
        }
        // One model on one route is tried once: a `default` role on Go and a `bulk` role on the
        // same Go model would otherwise run the same thing twice.
        let mut seen: Vec<(Endpoint, String)> = Vec::new();
        all.retain(|c| {
            let key = (c.spec.endpoint, c.model_id());
            let new = !seen.contains(&key);
            if new {
                seen.push(key);
            }
            new
        });
        all
    }

    /// The ids of the enabled connections that are marked failed, in config order.
    fn marked_connections(&self) -> Vec<String> {
        let marked = status::failed(self.env());
        self.cfg
            .connections
            .iter()
            .filter(|c| c.enabled && marked.contains_key(&c.id))
            .map(|c| c.id.clone())
            .collect()
    }

    /// Step 4 for one candidate.
    fn attempt(&mut self, cand: &Candidate, number: u32) -> Step<Flow> {
        self.res.role = cand.role;
        self.res.endpoint = Some(cand.spec.endpoint);
        self.res.model = Some(cand.spec.model.clone());
        self.res.connection = cand.conn.as_ref().map(|c| c.id.clone());
        self.res.cost_basis = match cand.spec.endpoint {
            Endpoint::Console => "list",
            Endpoint::Go => "go-tokens",
        };
        let id = cand.model_id();
        // Defense in depth: the pairing rule again, on the id that is sent.
        check_pair(cand.spec.endpoint, &id).map_err(|e| Stop::unavailable(e.to_string()))?;

        let folder = match self.args.mode {
            Mode::Write => self.new_worktree(number)?,
            Mode::Read => self.read_folder.clone(),
        };
        let wrapper = match (&self.args.test, self.args.mode) {
            (Some(test), Mode::Write) => Some(self.write_wrapper(&folder, test)?),
            _ => None,
        };
        self.wrapper_written |= wrapper.is_some();
        let text = brief(
            self.args.mode,
            &self.brief_spec(),
            &self.args.scope,
            wrapper.as_deref(),
            None,
        );
        let end = self.run_engine(cand, &id, &folder, wrapper.as_deref(), text)?;
        match self.settle(end, cand, false)? {
            None => {
                self.discard_current();
                Ok(Flow::Next)
            }
            Some(answer) => {
                match self.args.mode {
                    Mode::Read => self.finish_read(&answer)?,
                    Mode::Write => {
                        self.finish_write(cand, &id, &folder, wrapper.as_deref())?;
                    }
                }
                Ok(Flow::Done)
            }
        }
    }

    fn new_worktree(&mut self, number: u32) -> Step<PathBuf> {
        let wt = worktree::create(self.env(), self.repo, &self.run_id, number, &self.args.base)
            .map_err(|e| Stop::unavailable(format!("cannot create the worktree: {e}")))?;
        let path = wt.path.clone();
        // The worktree is the run's from here: a failure below discards it.
        self.wt = Some(wt);
        // The worker has not run yet: this is the file git wrote. If it cannot be read, nothing
        // later could be checked against it.
        self.git_pointer = fs::read(path.join(".git")).map_err(|e| {
            Stop::failed(format!("cannot read the .git file of the job folder: {e}"))
        })?;
        Ok(path)
    }

    /// Fails the job when the folder's `.git` file is not what git wrote. Called before any git
    /// call that runs in the folder: that file is the worker's to change, and git follows it.
    fn check_git_pointer(&self, folder: &Path) -> Step<()> {
        let path = folder.join(".git");
        // The size is compared before the file is read: a worker's file can be any size.
        let intact = fs::symlink_metadata(&path).is_ok_and(|m| {
            m.file_type().is_file()
                && usize::try_from(m.len()).is_ok_and(|n| n == self.git_pointer.len())
        }) && fs::read(&path).is_ok_and(|bytes| bytes == self.git_pointer);
        if intact {
            return Ok(());
        }
        Err(Stop::failed(
            "the worker or the tests changed the .git file of the job folder",
        ))
    }

    /// Writes the worker's `run-tests` wrapper. The container's group is settled here, before the
    /// worker starts: a folder in the root group runs with the user's own group, and a job that
    /// would run with group 0 ends before any paid run (the same rule as the job's own test run).
    fn write_wrapper(&self, folder: &Path, test: &TestSpec) -> Step<PathBuf> {
        let ids = self
            .deps
            .tests
            .ids(folder)
            .map_err(|e| Stop::unavailable(format!("cannot read the job folder: {e}")))?;
        let (uid, gid) = ids
            .container()
            .map_err(|why| Stop::unavailable(not_started_reason(&why)))?;
        // The wrapper pins the Docker host and context the caller has, and no other variable.
        scripts::write_test_wrapper(
            &self.run_dir,
            folder,
            self.deps.docker,
            &test.image,
            &test.command,
            uid,
            gid,
            &self.run_id,
            self.env().get("DOCKER_HOST"),
            self.env().get("DOCKER_CONTEXT"),
        )
        .map_err(|e| Stop::unavailable(format!("cannot write the test wrapper: {e}")))
    }

    /// The environment of `docker` calls of ours: the wrapper's own (`env -i`, a fixed `PATH`,
    /// `HOME`, and the host and context pinned from the caller's environment).
    fn docker_env(&self) -> Vec<(&'static str, String)> {
        let home = self.env().get("HOME").unwrap_or("/").to_string();
        let mut vars = vec![("PATH", "/usr/bin:/bin".to_string()), ("HOME", home)];
        for name in ["DOCKER_HOST", "DOCKER_CONTEXT"] {
            if let Some(v) = self.env().get(name).filter(|v| !v.is_empty()) {
                vars.push((name, v.to_string()));
            }
        }
        vars
    }

    /// Runs `docker <args>` with the job's pinned environment and returns its output. It ends the
    /// call after [`DOCKER_CALL`], and waits at most [`DOCKER_READ`] more for its output.
    fn docker(&self, args: &[&str]) -> Result<Vec<u8>, DockerError> {
        use std::process::{Command, Stdio};
        let (mut reader, writer) =
            std::io::pipe().map_err(|e| DockerError::Failed(format!("no pipe: {e}")))?;
        let mut cmd = Command::new(self.deps.docker);
        cmd.args(args)
            .env_clear()
            .envs(self.docker_env())
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(Stdio::null());
        anthology_core::sys::new_session(&mut cmd);
        let spawned = cmd.spawn();
        // The pipe ends when the child's copy closes: ours must go first.
        drop(cmd);
        // Only a program that is not there, or that we may not run, started nothing; any other
        // error (no memory, no processes) says nothing about what is running.
        let mut child = spawned.map_err(|e| match e.kind() {
            ErrorKind::NotFound | ErrorKind::PermissionDenied => {
                DockerError::NotStarted(e.to_string())
            }
            _ => DockerError::Failed(format!("cannot start docker: {e}")),
        })?;
        let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let reading = std::thread::Builder::new()
            .name("helper-docker-read".to_string())
            .spawn(move || {
                let mut out = Vec::new();
                let _ = reader.read_to_end(&mut out);
                let _ = tx.send(out);
            });
        if let Err(e) = reading {
            anthology_core::sys::kill_group(child.id());
            let _ = child.wait();
            return Err(DockerError::Failed(format!(
                "cannot read docker's output: {e}"
            )));
        }
        let deadline = std::time::Instant::now() + DOCKER_CALL;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Some(status),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    anthology_core::sys::kill_group(child.id());
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let name = args.first().unwrap_or(&"");
        match status {
            None => Err(DockerError::Failed(format!("docker {name} did not finish"))),
            Some(s) if !s.success() => {
                Err(DockerError::Failed(format!("docker {name} ended with {s}")))
            }
            // A process docker left may hold the pipe open: the output is waited for a little, and
            // an output that did not come is no answer (an empty one would read as "none left").
            Some(_) => rx.recv_timeout(DOCKER_READ).map_err(|_| {
                DockerError::Failed(format!("docker {name}: its output was not read"))
            }),
        }
    }

    /// The ids of the containers that carry this job's label.
    fn listed_test_containers(&self) -> Result<Vec<String>, DockerError> {
        let label = format!("label=anthology-helper-run={}", self.run_id);
        let listed = self.docker(&["ps", "-q", "--filter", &label])?;
        Ok(String::from_utf8_lossy(&listed)
            .split_whitespace()
            .filter(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_string)
            .collect())
    }

    /// Kills the test containers this job started (they carry the label
    /// `anthology-helper-run=<run_id>`, the worker's `run-tests` wrapper and the job's own test
    /// run alike), then lists them again: a worker that is stopped can leave one running, and it
    /// mounts the job folder. It fails closed. A container list that cannot be had, or a container
    /// that is still listed after the kill (whatever the kill's own exit status said), ends the
    /// job: no git runs in the folder while one may be running. Each error is noted in the run's
    /// log. A `docker` that is not there, or that we may not run, started no container, so it is
    /// no failure: the worker's wrapper runs the same program.
    fn kill_test_containers(&self) -> Step<()> {
        if !self.wrapper_written {
            return Ok(());
        }
        let left = Stop::failed("test containers could not be stopped");
        let ids = match self.listed_test_containers() {
            Ok(ids) => ids,
            Err(DockerError::NotStarted(e)) => {
                self.note(&format!("listing the test containers failed: {e}"));
                return Ok(());
            }
            Err(DockerError::Failed(e)) => {
                self.note(&format!("listing the test containers failed: {e}"));
                return Err(left);
            }
        };
        if ids.is_empty() {
            return Ok(());
        }
        let mut args = vec!["kill"];
        args.extend(ids.iter().map(String::as_str));
        // `docker kill` exits non-zero when one container is gone already (it ended between the
        // list and the kill): the second list decides, not the exit status.
        if let Err(e) = self.docker(&args) {
            self.note(&format!("killing the test containers failed: {e}"));
        }
        match self.listed_test_containers() {
            Ok(rest) if rest.is_empty() => Ok(()),
            Ok(_) => {
                self.note("test containers are still listed after the kill");
                Err(left)
            }
            Err(e) => {
                self.note(&format!("listing the test containers again failed: {e}"));
                Err(left)
            }
        }
    }

    /// The spec, and where the worker finds the input files.
    fn brief_spec(&self) -> String {
        if self.input_files.is_empty() {
            return self.spec_text.clone();
        }
        let mut text = format!(
            "{}\n\nInput files (read only):\n",
            self.spec_text.trim_end()
        );
        for file in &self.input_files {
            text.push_str(&format!("- {}\n", file.display()));
        }
        text
    }

    /// The tool rules of the job. The filter denies the run folder to Read and to Edit, except
    /// that the inputs may sit inside it; a path it cannot hold stops the job.
    fn filter(&self, folder: &Path, wrapper: Option<&Path>) -> Step<Filter> {
        let private = [helper_dir(self.env()).join("keyhelpers")];
        let key = key_dir(self.env());
        filter::build(&FilterInput {
            mode: self.args.mode,
            folder,
            inputs_dir: self.inputs_dir.as_deref(),
            wrapper,
            mcp_tools: &self.args.mcp_tools,
            skills: &self.args.skills,
            private_dirs: &private,
            key_dir: &key,
            run_dir: &self.run_dir,
        })
        .map_err(|e| Stop::unavailable(format!("cannot build the tool rules: {e}")))
    }

    /// Starts the engine and drives it to its end.
    fn run_engine(
        &mut self,
        cand: &Candidate,
        id: &str,
        folder: &Path,
        wrapper: Option<&Path>,
        text: String,
    ) -> Step<AttemptEnd> {
        // Before each start: the first, a retry, the next candidate.
        self.check_cancel()?;
        let _ = write_private(&self.run_dir.join("brief.md"), text.as_bytes());
        let mcp_config = match &self.mcp_subset {
            Some(subset) => Some(
                mcp::write_subset(&self.run_dir, subset)
                    .map_err(|e| Stop::unavailable(format!("cannot write the MCP subset: {e}")))?,
            ),
            None => None,
        };
        let job = EngineJob {
            folder: folder.to_path_buf(),
            run_dir: self.run_dir.clone(),
            endpoint: cand.spec.endpoint,
            model_id: id.to_string(),
            brief: text,
            filter: self.filter(folder, wrapper)?,
            mcp_config,
            key_helper: self.key_helper.clone(),
            log: self.run_dir.join("log.jsonl"),
        };
        let mut run = self
            .deps
            .engine
            .start(&job)
            .map_err(|e| Stop::unavailable(format!("cannot start the worker: {e}")))?;
        self.res.attempts += 1;
        self.res.log = Some(job.log.clone());
        self.went_to_go |= cand.spec.endpoint == Endpoint::Go;
        let expect = Expect {
            api_key_source: EXPECTED_API_KEY_SOURCE.to_string(),
            model: id.to_string(),
        };
        let windows = Windows {
            start: Duration::from_secs(self.cfg.start_secs),
            stall: Duration::from_secs(self.cfg.stall_secs),
        };
        let end = match self.deps.cancel.as_deref() {
            Some(cancel) => drive(
                &mut Watched {
                    inner: run.as_mut(),
                    cancel,
                },
                &expect,
                &windows,
            ),
            None => drive(run.as_mut(), &expect, &windows),
        };
        // The worker and everything it started end before the folder is read.
        run.stop();
        drop(run);
        // The Go route reports a cost it cannot price: it is dropped here, so it is never booked.
        let end = if cand.spec.endpoint == Endpoint::Go {
            end.ignoring_cost()
        } else {
            end
        };
        if let AttemptEnd::Completed {
            tokens, cost_usd, ..
        } = &end
        {
            self.count(cand, *tokens, *cost_usd);
        }
        // A test container the worker started through `run-tests` outlives the worker. If one
        // cannot be stopped, the job ends here, before git reads the folder.
        self.kill_test_containers()?;
        // A stop signal during the run ends the job, whatever the worker last said.
        self.check_cancel()?;
        Ok(end)
    }

    /// Adds a finished run's tokens and, on the Console, its cost. The cost of a Go run is a guess
    /// of Claude Code's for a model it does not know: it is ignored.
    fn count(&mut self, cand: &Candidate, tokens: Tokens, cost: Option<f64>) {
        let t = &mut self.res.tokens;
        t.input = t.input.saturating_add(tokens.input);
        t.cache_read = t.cache_read.saturating_add(tokens.cache_read);
        t.cache_write = t.cache_write.saturating_add(tokens.cache_write);
        t.output = t.output.saturating_add(tokens.output);
        // A Go run arrives here with no cost: `run_engine` dropped it.
        if let Some(usd) = cost.filter(|c| c.is_finite() && *c >= 0.0) {
            self.res.cost_usd = Some(self.res.cost_usd.unwrap_or(0.0) + usd);
            if let Some(conn) = &cand.conn {
                self.spend.push((conn.id.clone(), usd));
            }
        }
    }

    /// What an attempt's end means. `Ok(Some(text))` is a finished run; `Ok(None)` sends the job
    /// to the next candidate; `Err` ends the job. A retry never moves down the chain.
    fn settle(&mut self, end: AttemptEnd, cand: &Candidate, retry: bool) -> Step<Option<String>> {
        match end {
            AttemptEnd::Completed { text, .. } => Ok(Some(text)),
            AttemptEnd::InitMismatch(m) => Err(Stop::unavailable(format!(
                "the worker did not start as the run was set up: {m}"
            ))),
            AttemptEnd::Stalled => Err(Stop::failed("the worker went silent for the stall time")),
            AttemptEnd::Crashed { code, text } => Err(Stop::failed(format!(
                "the worker ended with no result (code {code}): {}",
                one_line(&text, WORKER_TEXT_CHARS)
            ))),
            AttemptEnd::Failed(failure) => self.on_failure(failure, cand, retry),
        }
    }

    /// When the Go usage frees up: the reset time of the window that is used up, or the earliest
    /// of them when several are. `None` when the meter cannot be read or no window is used up (or
    /// names a time that does not read as one). The time is written in UTC, as the worker's own
    /// are.
    fn go_quota_reset(&self) -> Option<String> {
        let usage = go_usage(self.deps.http, self.deps.key).ok()?;
        usage
            .windows
            .iter()
            .filter(|w| w.exhausted())
            .filter_map(|w| iso_epoch(w.resets_at.as_deref()?))
            .min()
            .map(iso_utc)
    }

    fn on_failure(
        &mut self,
        failure: Failure,
        cand: &Candidate,
        retry: bool,
    ) -> Step<Option<String>> {
        let stop_on_retry = |what: &str| Stop::failed(format!("{what} during the retry"));
        match failure {
            Failure::Down => {
                if retry {
                    return Err(stop_on_retry("the service stopped answering"));
                }
                self.down_seen = true;
                Ok(None)
            }
            Failure::Quota { resets_at } => {
                if cand.spec.endpoint == Endpoint::Go {
                    let mut stop = Stop::new(Status::Quota, "the Go usage limit is reached");
                    // The worker's first sign names no time: the usage meter does.
                    stop.resets_at = self.go_quota_reset().or(resets_at);
                    return Err(stop);
                }
                // A quota that named its reset time is over then: the mark ends with it.
                self.mark(cand, "quota", resets_at.as_deref().and_then(iso_epoch));
                if retry {
                    return Err(stop_on_retry("the connection hit its quota"));
                }
                if let Some(new) = resets_at {
                    self.earliest_reset = Some(match self.earliest_reset.take() {
                        Some(old) if !is_earlier(&new, &old) => old,
                        _ => new,
                    });
                }
                Ok(None)
            }
            // Credit, auth and access: the connection is no good until the user acts.
            dead => {
                let word = failure_word(&dead);
                self.mark(cand, word, None);
                self.refused |= matches!(dead, Failure::Auth | Failure::Access);
                if retry {
                    return Err(stop_on_retry(&format!("the connection failed ({word})")));
                }
                Ok(None)
            }
        }
    }

    /// Marks a connection failed; the mark ends at `until` when it has one. A Go role has no
    /// connection to mark.
    fn mark(&self, cand: &Candidate, reason: &str, until: Option<i64>) {
        if let Some(conn) = &cand.conn {
            let _ =
                status::mark_failed_until(self.env(), &conn.id, reason, (self.deps.now)(), until);
        }
    }

    /// Step 6: the answer goes to `<ah>/helper/out/<run_id>.md` (folder 700, file 600, a file that
    /// is new). No caller names the path: the result's `out` field does.
    fn finish_read(&mut self, answer: &str) -> Step<()> {
        if answer.trim().is_empty() {
            return Err(Stop::failed("the worker's answer is empty"));
        }
        if answer.len() > MAX_ANSWER_BYTES {
            return Err(Stop::failed("the worker's answer is over 1 MiB"));
        }
        let dir = helper_dir(self.env()).join("out");
        let out = dir.join(format!("{}.md", self.run_id));
        let fail = |e: std::io::Error| Stop::failed(format!("cannot write {}: {e}", out.display()));
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(fail)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(fail)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&out)
            .map_err(fail)?;
        if let Err(e) = file.write_all(answer.as_bytes()) {
            // A half answer is no answer: the result names a file only when it holds all of it.
            let _ = fs::remove_file(&out);
            return Err(fail(e));
        }
        self.res.out = Some(out);
        Ok(())
    }

    /// Step 5: the diff checks, the tests with one retry, the commit.
    fn finish_write(
        &mut self,
        cand: &Candidate,
        id: &str,
        folder: &Path,
        wrapper: Option<&Path>,
    ) -> Step<()> {
        let env = self.deps.env;
        let stall = Duration::from_secs(self.cfg.stall_secs);
        let mut artifacts: Vec<String> = Vec::new();
        let Some(wt) = self.wt.clone() else {
            return Err(Stop::failed("the job has no worktree"));
        };
        let changes = loop {
            self.check_git_pointer(folder)?;
            let changes: Vec<_> = scope::changes(env, folder, &wt.git_dir)
                .map_err(|e| Stop::failed(format!("the diff could not be read: {e}")))?
                .into_iter()
                .filter(|c| !artifacts.contains(&c.path))
                .collect();
            let violations = scope::check(&changes, &self.args.scope, self.args.writes_tests);
            if !violations.is_empty() {
                return Err(Stop::failed(violations_text(&violations)));
            }
            if changes.is_empty() {
                return Err(Stop::failed("the worker made no changes"));
            }
            let Some(test) = &self.args.test else {
                break changes;
            };
            // Before the test run: nothing new starts once the flag is set.
            self.check_cancel()?;
            let outcome = self.deps.tests.run_for_job(
                folder,
                test,
                stall,
                self.deps.cancel.as_deref(),
                &self.run_id,
            );
            // The run's container carries the job's label: one that is still there ends the job
            // before git reads the folder again.
            self.kill_test_containers()?;
            // A run that was stopped by the flag says nothing about the tests.
            self.check_cancel()?;
            // The tests never started: no test failed, and a retry would be refused the same way.
            // `res.tests` stays `not-run`.
            if outcome.refused {
                return Err(Stop::failed(not_started_reason(&outcome.tail)));
            }
            if outcome.stalled {
                self.res.tests = "stalled";
                return Err(Stop::failed("test stalled"));
            }
            if outcome.passed {
                self.res.tests = "passed";
                break changes;
            }
            self.res.tests = "failed";
            if self.retried {
                return Err(Stop::failed("the tests failed twice"));
            }
            self.retried = true;
            // What the test run left in the folder (an unignored build file, a rewritten lock
            // file) is not the worker's change: the retry is judged without it, and it is never
            // committed.
            self.check_git_pointer(folder)?;
            let after = scope::changes(env, folder, &wt.git_dir)
                .map_err(|e| Stop::failed(format!("the diff could not be read: {e}")))?;
            artifacts.extend(
                after
                    .into_iter()
                    .map(|c| c.path)
                    .filter(|p| !changes.iter().any(|c| &c.path == p)),
            );
            let text = brief(
                self.args.mode,
                &self.brief_spec(),
                &self.args.scope,
                wrapper,
                Some(&outcome.tail),
            );
            let end = self.run_engine(cand, id, folder, wrapper, text)?;
            if self.settle(end, cand, true)?.is_none() {
                return Err(Stop::failed("the retry did not finish"));
            }
        };

        let Some(title) = commit_title(&self.spec_text) else {
            return Err(Stop::failed(
                "the spec has no text to make a commit title from",
            ));
        };
        let paths: Vec<String> = changes.into_iter().map(|c| c.path).collect();
        // The commit names the worktree's own git directory and the sha the branch was cut from;
        // the folder's `.git` file is not read. It is checked all the same.
        self.check_cancel()?;
        self.check_git_pointer(folder)?;
        let made = commit(env, folder, &wt.git_dir, &wt.base_sha, &paths, &title)
            .map_err(|e| Stop::failed(format!("the commit was refused: {e}")))?;
        if made.sha.is_none() {
            self.notes
                .push("the commit was made but its sha could not be read".to_string());
        }
        self.notes.extend(made.note);
        self.res.commit = made.sha;
        self.res.changed_lines = changed_lines(env, folder, &wt);
        self.res.worktree = Some(wt.path);
        self.res.branch = Some(wt.branch);
        Ok(())
    }

    /// Removes the current worktree and its branch. A failure is logged, and the run goes on; the
    /// worktree is named in the result.
    fn discard_current(&mut self) {
        let Some(wt) = self.wt.take() else {
            return;
        };
        if let Err(e) = worktree::discard(self.env(), self.repo, &wt.path, &wt.branch) {
            self.note(&format!("discard failed for {}: {e}", wt.path.display()));
            self.leftovers.push(wt.path);
        }
    }

    /// A line in the run's log that comes from us, not from the worker.
    fn note(&self, text: &str) {
        let mut m = Map::new();
        m.insert("helper".to_string(), Value::Str(text.to_string()));
        let mut line = json::dumps(&Value::Object(m), &ONE_LINE);
        line.push('\n');
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.run_dir.join("log.jsonl"));
        if let Ok(mut file) = log {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// Step 7: the always-steps, then the result.
    fn finish(mut self, ended: Step<()>) -> JobResult {
        // A stop signal can kill a git call that is running (the commit, the status): the job
        // then ends with that call's error. A signal that came before the end is an interruption,
        // whatever else went wrong; only a job that is done stays done.
        let ended = match ended {
            Err(_) if self.cancel_set() => {
                self.interrupted = true;
                Err(Stop::failed("interrupted"))
            }
            other => other,
        };
        match ended {
            Ok(()) => {
                self.res.status = Status::Done;
                self.res.reason = None;
                // The finished job keeps its worktree: it is the result.
                self.wt = None;
            }
            Err(stop) => {
                self.res.status = stop.status;
                self.res.reason = Some(stop.reason);
                self.res.resets_at = stop.resets_at;
                // What the lead does about a quota: the config says, and `--urgent` says now.
                if stop.status == Status::Quota {
                    self.res.on_quota = Some(if self.args.urgent {
                        QuotaBehavior::SonnetNow.name()
                    } else {
                        self.cfg.quota.name()
                    });
                }
                // Only a finished job keeps its worktree.
                self.discard_current();
                self.res.worktree = None;
                self.res.branch = None;
            }
        }
        let mut more = std::mem::take(&mut self.notes);
        if !self.leftovers.is_empty() {
            let names: Vec<String> = self
                .leftovers
                .iter()
                .map(|p| p.display().to_string())
                .collect();
            more.push(format!("worktree left behind: {}", names.join(", ")));
        }
        if !more.is_empty() {
            let mut parts: Vec<String> = self.res.reason.take().into_iter().collect();
            parts.extend(more);
            self.res.reason = Some(parts.join("; "));
        }
        let now = (self.deps.now)();
        self.res.secs = u64::try_from(now.saturating_sub(self.started)).unwrap_or(0);

        let month = spend::month_of(now);
        for (conn, usd) in &self.spend {
            let _ = spend::add(self.env(), conn, &month, *usd);
        }
        if self.went_to_go && !self.interrupted {
            self.snapshot_go_usage(now);
        }
        // A job that was interrupted says nothing about its model: no entry, so a Ctrl-C never
        // lowers a pass rate.
        if self.res.attempts > 0 && !self.interrupted {
            let outcome = match (self.res.status, self.retried) {
                (Status::Done, false) => Outcome::FirstRun,
                (Status::Done, true) => Outcome::AfterRetry,
                _ => Outcome::Failed,
            };
            let _ = record::append(
                self.env(),
                &Entry {
                    ts: self.started,
                    engine: self.res.engine.to_string(),
                    model: self.res.model.clone().unwrap_or_default(),
                    mode: self.args.mode,
                    repo: record::repo_hash(self.repo),
                    outcome,
                    status: self.res.status.name().to_string(),
                    tokens: self.res.tokens,
                    secs: self.res.secs,
                    cost_usd: self.res.cost_usd,
                    connection: self.res.connection.clone(),
                    branch: self.res.branch.clone(),
                    commit: self.res.commit.clone(),
                },
            );
        }
        // `self.files` goes with `self`: the key helper, settings, MCP subset, wrapper and the
        // input copies are deleted here.
        self.res.clone()
    }

    /// One line in `go-usage.jsonl`: the windows as the Go meter shows them now, and this job's
    /// tokens. Best effort, written for the report, never read to decide anything.
    fn snapshot_go_usage(&self, now: i64) {
        let Ok(usage) = go_usage(self.deps.http, self.deps.key) else {
            return;
        };
        let count = |n: u64| Value::Int(Int::Small(i64::try_from(n).unwrap_or(i64::MAX)));
        let mut tokens = Map::new();
        tokens.insert("input".to_string(), count(self.res.tokens.input));
        tokens.insert("cache_read".to_string(), count(self.res.tokens.cache_read));
        tokens.insert(
            "cache_write".to_string(),
            count(self.res.tokens.cache_write),
        );
        tokens.insert("output".to_string(), count(self.res.tokens.output));
        let mut m = Map::new();
        m.insert("ts".to_string(), Value::Int(Int::Small(now)));
        m.insert(
            "model".to_string(),
            self.res.model.clone().map_or(Value::Null, Value::Str),
        );
        m.insert("tokens".to_string(), Value::Object(tokens));
        m.insert("rolling_pct".to_string(), percent(usage.rolling_pct));
        m.insert("weekly_pct".to_string(), percent(usage.weekly_pct));
        m.insert("monthly_pct".to_string(), percent(usage.monthly_pct));
        let mut line = json::dumps(&Value::Object(m), &ONE_LINE);
        line.push('\n');
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(helper_dir(self.env()).join("go-usage.jsonl"));
        if let Ok(mut file) = file {
            let _ = file.write_all(line.as_bytes());
        }
    }
}

/// A worker that panics the run (or any bug in it) must not leave its worktree and branch: a job
/// that did not finish keeps neither. A finished job has cleared `wt` already.
impl Drop for Run<'_, '_> {
    fn drop(&mut self) {
        // A worker that panicked the run may have left a test container that mounts the folder.
        // The run is over: a failure is in the log already, and there is no job left to end.
        let _ = self.kill_test_containers();
        self.discard_current();
    }
}

/// Why a file was not opened for a job.
enum Refused {
    /// The file is, or is in, a private folder, or is a file of one under another name.
    Private,
    /// It could not be opened or judged. The job refuses it: what cannot be judged is not read.
    Io(std::io::Error),
}

/// What no job may read: the key folder, the helper's own folder, and the files in them.
struct Private {
    dirs: [PathBuf; 2],
}

impl Private {
    fn new(env: &Env) -> Private {
        Private {
            dirs: [key_dir(env), helper_dir(env)],
        }
    }

    /// Is the real path `real` in a private folder: under the canonical one, spelled with
    /// `.config` and `anthology-helper` in a row, or the same folder (device and inode) as a
    /// private one or below it?
    fn is_private(&self, real: &Path) -> bool {
        let inside = self.dirs.iter().any(|dir| {
            let dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
            real.starts_with(dir)
        });
        let ids: Vec<(u64, u64)> = self.dirs.iter().filter_map(|dir| identity(dir)).collect();
        inside || names_key_folder(real) || is_or_under(real, &ids)
    }

    /// Does the real path `real` hold a private folder: is it one of their ancestors, by name or
    /// by device and inode? A worker that may read `real` may read down into it.
    fn holds_private(&self, real: &Path) -> bool {
        let Some(id) = identity(real) else {
            return false;
        };
        self.dirs.iter().any(|dir| {
            let canonical = fs::canonicalize(dir).unwrap_or_else(|_| dir.clone());
            [dir.as_path(), canonical.as_path()]
                .iter()
                .any(|d| d.ancestors().any(|a| identity(a) == Some(id)))
        })
    }

    /// The (device, inode) of every regular file directly in a private folder.
    fn guarded_files(&self) -> Vec<(u64, u64)> {
        self.dirs
            .iter()
            .filter_map(|dir| fs::read_dir(dir).ok())
            .flat_map(|entries| entries.flatten())
            .filter_map(|entry| fs::symlink_metadata(entry.path()).ok())
            .filter(|meta| meta.file_type().is_file())
            .map(|meta| (meta.dev(), meta.ino()))
            .collect()
    }

    /// Opens the real path `real` once, without following a link at its last step, and judges
    /// the file that was opened, not the name. A link in a folder above the file can be swapped
    /// for another after `real` was made, so the opened file is asked where it really is
    /// ([`fd_path`]); the answer must not be a private place, and one that cannot be had refuses
    /// the file. A file with more than one name must not be one of the files of a private folder
    /// (a hard link to the key file, another key file or the config lies in a folder that is not
    /// private).
    fn open(&self, real: &Path) -> Result<File, Refused> {
        let file = open_nofollow(real).map_err(Refused::Io)?;
        let meta = file.metadata().map_err(Refused::Io)?;
        let seen = fd_path(&file).map_err(Refused::Io)?;
        if self.is_private(&seen) {
            return Err(Refused::Private);
        }
        if meta.nlink() > 1 && self.guarded_files().contains(&(meta.dev(), meta.ino())) {
            return Err(Refused::Private);
        }
        Ok(file)
    }
}

/// Opens `path` for reading without following a link at its last step. It does not wait for a
/// pipe to get a writer; the caller checks that the file it got is a regular one.
fn open_nofollow(path: &Path) -> std::io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// The device and inode of `path`, when it exists.
fn identity(path: &Path) -> Option<(u64, u64)> {
    fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// Whether `path` or a folder above it is one of the folders `ids` names.
fn is_or_under(path: &Path, ids: &[(u64, u64)]) -> bool {
    path.ancestors()
        .any(|a| identity(a).is_some_and(|id| ids.contains(&id)))
}

/// Whether the components of `path` hold `.config` and, right after it, `anthology-helper`: the
/// key folder, by whatever the folders above it are called.
fn names_key_folder(path: &Path) -> bool {
    let parts: Vec<_> = path.components().collect();
    parts.windows(2).any(|w| {
        w[0].as_os_str().eq_ignore_ascii_case(".config")
            && w[1].as_os_str().eq_ignore_ascii_case("anthology-helper")
    })
}

/// One line, with no space after `,` or `:`.
const ONE_LINE: DumpOpts = DumpOpts {
    item_sep: ",",
    key_sep: ":",
    ..json::PY_DEFAULT
};

/// A whole percentage as an integer, as the meter reports it.
fn percent(p: Option<f64>) -> Value {
    match p {
        Some(p) if p.is_finite() && p.fract() == 0.0 && p.abs() < 1e15 => {
            Value::Int(Int::Small(p as i64))
        }
        Some(p) if p.is_finite() => Value::Float(p),
        _ => Value::Null,
    }
}

/// Is the ISO-8601 time `a` before `b`? A time that does not parse is never earlier.
fn is_earlier(a: &str, b: &str) -> bool {
    match (iso_epoch(a), iso_epoch(b)) {
        (Some(a), Some(b)) => a < b,
        (Some(_), None) => true,
        _ => false,
    }
}

/// Epoch seconds of `YYYY-MM-DDTHH:MM[:SS[.fraction]][Z|+HH[:MM]|-HH[:MM]]`; no zone is UTC.
fn iso_epoch(text: &str) -> Option<i64> {
    let num = |s: &str| s.parse::<i64>().ok();
    let (date, time) = text.split_once('T')?;
    let mut d = date.split('-');
    let (y, m, day) = (num(d.next()?)?, num(d.next()?)?, num(d.next()?)?);
    let zone_at = time.find(['Z', '+', '-']).unwrap_or(time.len());
    let (clock, zone) = time.split_at(zone_at);
    let mut c = clock.split(':');
    let hour = num(c.next()?)?;
    let minute = num(c.next()?)?;
    let second = c
        .next()
        .and_then(|s| num(s.split('.').next()?))
        .unwrap_or(0);
    let offset = match zone.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let digits: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
            let (h, mi) = (
                num(digits.get(..2)?)?,
                num(digits.get(2..4).unwrap_or("0"))?,
            );
            let secs = h.checked_mul(3600)?.checked_add(mi.checked_mul(60)?)?;
            if sign == '+' {
                secs
            } else {
                secs.checked_neg()?
            }
        }
        _ => 0,
    };
    // Days from the civil date (Howard Hinnant). Every figure comes from text that is not ours (an
    // API error message), so each step is checked: a time that does not fit is no time.
    let y = if m <= 2 { y.checked_sub(1)? } else { y };
    let era = y.div_euclid(400);
    let yoe = y.checked_sub(era.checked_mul(400)?)?;
    let doy = 153i64
        .checked_mul(m.checked_add(9)? % 12)?
        .checked_add(2)?
        .checked_div(5)?
        .checked_add(day)?
        .checked_sub(1)?;
    let doe = yoe
        .checked_mul(365)?
        .checked_add(yoe / 4)?
        .checked_sub(yoe / 100)?
        .checked_add(doy)?;
    let days = era
        .checked_mul(146_097)?
        .checked_add(doe)?
        .checked_sub(719_468)?;
    days.checked_mul(86_400)?
        .checked_add(hour.checked_mul(3600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?
        .checked_sub(offset)
}

/// The word a failed connection is marked with.
fn failure_word(f: &Failure) -> &'static str {
    match f {
        Failure::Credit => "credit",
        Failure::Auth => "auth",
        Failure::Access => "access",
        Failure::Quota { .. } => "quota",
        Failure::Down => "down",
    }
}

/// The result reason for tests that never started. A refusal (`refused: <why>`) reads
/// `test run refused: <why>`; any other text (the folder or Docker was not there) reads
/// `test run could not start: <text>`.
fn not_started_reason(tail: &str) -> String {
    let tail = tail.trim();
    match tail.strip_prefix("refused: ") {
        Some(why) => format!("test run refused: {why}"),
        None => format!("test run could not start: {tail}"),
    }
}

fn violations_text(violations: &[Violation]) -> String {
    let mut text: Vec<String> = violations
        .iter()
        .take(SHOWN_VIOLATIONS)
        .map(ToString::to_string)
        .collect();
    if violations.len() > SHOWN_VIOLATIONS {
        text.push(format!("and {} more", violations.len() - SHOWN_VIOLATIONS));
    }
    text.join("; ")
}

/// `text` on one line, cut to `max` characters: it is worker text.
fn one_line(text: &str, max: usize) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect()
}

/// The lines added and removed since the commit the branch was cut from, from
/// `git diff --numstat <base> HEAD` on the worktree's own git directory (never the folder's
/// `.git` file), with no hooks and no external diff or text conversion.
fn changed_lines(env: &Env, folder: &Path, wt: &Worktree) -> Option<u64> {
    let git_dir = wt.git_dir.to_str()?;
    let mut args: Vec<&str> = SAFE_CONFIG.to_vec();
    args.extend([
        "--git-dir",
        git_dir,
        "diff",
        "--numstat",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        &wt.base_sha,
        "HEAD",
    ]);
    let out = TimedGit::default().run(&git_env(env), folder, &args)?;
    if out.code != 0 {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut total: u64 = 0;
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(added), Some(removed)) = (parts.next(), parts.next()) else {
            continue;
        };
        // A binary file shows `-` for both: it counts for nothing.
        total += added.parse::<u64>().unwrap_or(0) + removed.parse::<u64>().unwrap_or(0);
    }
    Some(total)
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fsx::atomic_write(path, bytes, 0o600, ".tmp-", ".part").map_err(|e| e.py_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_folder_is_named_by_two_components_in_a_row() {
        let names = |p: &str| names_key_folder(Path::new(p));
        assert!(names("/Users/someone/.config/anthology-helper/k.env"));
        assert!(names(
            "/System/Volumes/Data/Users/someone/.config/anthology-helper"
        ));
        assert!(names("/x/.CONFIG/Anthology-Helper/spec.md"));
        assert!(!names("/x/anthology-helper/spec.md"));
        assert!(!names("/x/.config/other/anthology-helper/spec.md"));
        assert!(!names("/x/.config-anthology-helper/spec.md"));
        assert!(!names("/x/anthology-helper/.config/spec.md"));
    }

    #[test]
    fn a_folder_with_the_same_device_and_inode_is_found_above_a_path() {
        // A firmlink or a bind mount gives one folder two paths that canonicalize to themselves;
        // the identity of the folder is what they share.
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("private");
        let other = dir.path().join("other");
        fs::create_dir_all(private.join("deep/er")).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(private.join("deep/er/note.md"), "x").unwrap();
        fs::write(other.join("note.md"), "x").unwrap();
        let ids = [identity(&private).unwrap()];

        assert!(is_or_under(&private, &ids));
        assert!(is_or_under(&private.join("deep/er/note.md"), &ids));
        assert!(!is_or_under(&other.join("note.md"), &ids));
        assert!(!is_or_under(&dir.path().join("private-not"), &ids));
        assert!(!is_or_under(&private.join("deep/er/note.md"), &[]));
    }

    /// A home with a key folder and a helper folder, the `Private` of it, and a folder beside it.
    fn private_world() -> (tempfile::TempDir, Private, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let home = fs::canonicalize(dir.path()).unwrap().join("home");
        let side = fs::canonicalize(dir.path()).unwrap().join("side");
        let env = Env::default().with_os("HOME", &home);
        for folder in [key_dir(&env), helper_dir(&env), side.clone()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(key_dir(&env).join("k.env"), "KEY=1\n").unwrap();
        fs::write(helper_dir(&env).join("record.json"), "{}\n").unwrap();
        fs::write(side.join("plain.txt"), "fine\n").unwrap();
        (dir, Private::new(&env), side)
    }

    #[test]
    fn a_file_that_is_opened_through_a_swapped_folder_is_judged_where_it_really_is() {
        // The path was clean when it was made; the folder in it is a link now. Nothing names a
        // private folder in the path, only the opened file knows where it is.
        let (_dir, private, side) = private_world();
        let to_key = side.join("swapped-key");
        std::os::unix::fs::symlink(&private.dirs[0], &to_key).unwrap();
        let to_helper = side.join("swapped-helper");
        std::os::unix::fs::symlink(&private.dirs[1], &to_helper).unwrap();

        for swapped in [to_key.join("k.env"), to_helper.join("record.json")] {
            assert!(
                matches!(private.open(&swapped), Err(Refused::Private)),
                "{}",
                swapped.display()
            );
        }
        assert!(private.open(&side.join("plain.txt")).is_ok());
        assert!(matches!(
            private.open(&side.join("missing.txt")),
            Err(Refused::Io(_))
        ));
    }

    #[test]
    fn a_hard_link_to_a_file_of_a_private_folder_is_refused_and_one_to_another_file_is_not() {
        let (_dir, private, side) = private_world();
        let other = side.join("other.txt");
        fs::hard_link(side.join("plain.txt"), &other).unwrap();
        for (private_file, name) in [
            (private.dirs[0].join("k.env"), "key.txt"),
            (private.dirs[1].join("record.json"), "record.txt"),
        ] {
            let link = side.join(name);
            fs::hard_link(&private_file, &link).unwrap();
            assert!(
                matches!(private.open(&link), Err(Refused::Private)),
                "{name}"
            );
        }
        assert!(private.open(&other).is_ok());
    }

    #[test]
    fn a_folder_that_holds_a_private_one_is_found_by_name_and_by_identity() {
        let (_dir, private, side) = private_world();
        let home = private.dirs[0]
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        assert!(private.holds_private(&home));
        assert!(private.holds_private(private.dirs[0].parent().unwrap()));
        assert!(private.holds_private(&private.dirs[1]));
        assert!(!private.holds_private(&side));
        assert!(!private.holds_private(&side.join("missing")));
    }

    #[test]
    fn a_time_reads_as_epoch_seconds_in_utc() {
        assert_eq!(iso_epoch("2026-12-05T18:00:00Z"), Some(1_796_493_600));
        assert_eq!(iso_epoch("2026-12-05T18:00"), Some(1_796_493_600));
        assert_eq!(iso_epoch("2026-12-05T18:00:00.250Z"), Some(1_796_493_600));
        // 03:00 at +05:00 is 22:00 UTC the day before.
        assert_eq!(iso_epoch("2026-12-06T03:00:00+05:00"), Some(1_796_508_000));
        assert_eq!(iso_epoch("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_epoch("not a time"), None);
    }

    #[test]
    fn a_time_that_does_not_fit_in_a_number_is_no_time() {
        // The year comes from the text of an API error: none of these may panic or wrap.
        for text in [
            "9223372036854775807-12-05T18:00:00Z",
            "9223372036854775807-01-01T00:00:00Z",
            "999999999999-01-01T00:00:00Z",
            "2026-9223372036854775807-05T18:00:00Z",
            "2026-12-9223372036854775807T18:00:00Z",
            "2026-12-05T9223372036854775807:00:00Z",
            "2026-12-05T18:9223372036854775807:00Z",
            "2026-12-05T18:00:9223372036854775807Z",
            "99999999999999999999-12-05T18:00:00Z",
        ] {
            assert_eq!(iso_epoch(text), None, "{text}");
        }
    }

    #[test]
    fn a_link_is_not_opened_and_a_file_is() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        fs::write(&file, "x").unwrap();
        let link = dir.path().join("l.txt");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(open_nofollow(&file).is_ok());
        assert!(open_nofollow(&link).is_err());
        assert!(open_nofollow(&dir.path().join("none")).is_err());
    }

    #[test]
    fn a_path_that_is_not_there_has_no_identity() {
        assert_eq!(identity(Path::new("/nonexistent/anthology/x")), None);
    }
}
