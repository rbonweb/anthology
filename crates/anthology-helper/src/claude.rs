//! The Claude Code engine: writes the run settings, builds the command line, runs `claude -p` in
//! its own process group and ends it, with everything it started, on request.
//!
//! The worker gets a small, fixed environment (see [`worker_env`]) and a per-run settings file
//! (see [`crate::settings`]); the brief goes on its standard input. Each output line, from the
//! standard output and the standard error alike, is appended to the run's log and handed to the
//! caller as an event. No cap of any kind is set: only the caller's stall detection ends a hung
//! worker.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::{Env, git, paths, sys};

use crate::config::EngineKind;
use crate::engine_standin::{Engine, EngineJob, EngineRun, Next, parse_line};
use crate::settings::{self, disallowed_tools};

/// What the init event's `apiKeySource` shows when the key came from our `apiKeyHelper` script.
/// Measured on Claude Code 2.1.332, fake endpoint and live: `apiKeyHelper`. A plain user
/// `claude -p` shows `none`, and a saved plan login shows `claude.ai`, so a different value means
/// the run is not using the helper's key.
pub const EXPECTED_API_KEY_SOURCE: &str = "apiKeyHelper";

/// The only names a worker gets from the caller's environment.
const KEPT_VARS: [&str; 11] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "CLAUDE_CONFIG_DIR",
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
];

/// How often `next` looks whether the worker has ended while it waits for output.
const TICK: Duration = Duration::from_millis(50);
/// How long `next` waits, after the output ended, for the worker itself to end, before it ends it.
const END_GRACE: Duration = Duration::from_secs(2);

fn is_executable(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// The `claude` to run: `CLAUDE_BIN` when it is an absolute path to an executable file, else the
/// first `claude` in an absolute entry of `PATH`.
pub fn find_claude(env: &Env) -> Option<PathBuf> {
    if let Some(bin) = env.get_os("CLAUDE_BIN") {
        let bin = PathBuf::from(bin);
        if bin.is_absolute() && is_executable(&bin) {
            return Some(bin);
        }
    }
    git::find_on_absolute_path("claude", env.get_os("PATH"))
}

/// The worker's environment: only the names in `KEPT_VARS`, when the caller has them (`PATH`
/// keeps its absolute entries only), plus the three variables every run sets. Nothing else is
/// copied, so no secret, no gateway setting and no `ANTHOLOGY_HOST_MODE` reaches the worker.
pub fn worker_env(parent: &Env) -> Env {
    let mut out = Env::default();
    for name in KEPT_VARS {
        let Some(value) = parent.get_os(name) else {
            continue;
        };
        if name == "PATH" {
            let absolute = std::env::split_paths(value).filter(|d| d.is_absolute());
            let joined = std::env::join_paths(absolute).unwrap_or_default();
            if !joined.is_empty() {
                out = out.with_os(name, joined);
            }
        } else {
            out = out.with_os(name, value);
        }
    }
    out.with("ENABLE_TOOL_SEARCH", "true")
        .with("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1")
        .with("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1")
}

/// The command line after the program name. The brief goes on standard input.
pub fn argv(job: &EngineJob, settings: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    let mut push = |s: &OsStr| args.push(s.to_os_string());
    push(OsStr::new("-p"));
    push(OsStr::new("--model"));
    push(OsStr::new(&job.model_id));
    push(OsStr::new("--output-format"));
    push(OsStr::new("stream-json"));
    push(OsStr::new("--verbose"));
    push(OsStr::new("--settings"));
    push(settings.as_os_str());
    push(OsStr::new("--no-session-persistence"));
    push(OsStr::new("--strict-mcp-config"));
    if let Some(mcp) = &job.mcp_config {
        push(OsStr::new("--mcp-config"));
        push(mcp.as_os_str());
    }
    if !job.filter.allowed_tools.is_empty() {
        push(OsStr::new("--allowedTools"));
        push(OsStr::new(&job.filter.allowed_tools.join(",")));
    }
    push(OsStr::new("--disallowedTools"));
    push(OsStr::new(&disallowed_tools(&job.filter).join(",")));
    // Skills stay off: a brief that starts with `/skill-name` expands one without this flag.
    push(OsStr::new("--disable-slash-commands"));
    args
}

/// The folder name Claude Code gives a working folder under `<config>/projects/`: every character
/// that is not an ASCII letter or digit becomes `-`.
fn project_key(folder: &Path) -> String {
    folder
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// What `claude -p` leaves behind in every working folder, even with session persistence off: an
/// empty `<config>/projects/<key>/memory/` folder (ruling R6). It records what was there before
/// the run, so that it removes only what this run made, and only while it is empty.
struct MemoryTrace {
    /// Per project folder: its path, whether it existed and whether its `memory` folder did.
    folders: Vec<(PathBuf, bool, bool)>,
}

impl MemoryTrace {
    fn before(parent: &Env, folder: &Path) -> MemoryTrace {
        let projects = paths::config_dir(parent).join("projects");
        // Claude Code may key on the folder as given or on its real path: watch both.
        let mut keys = vec![project_key(folder)];
        if let Ok(real) = fs::canonicalize(folder) {
            let key = project_key(&real);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let folders = keys
            .into_iter()
            .map(|key| {
                let dir = projects.join(key);
                let existed = dir.exists();
                let memory_existed = dir.join("memory").exists();
                (dir, existed, memory_existed)
            })
            .collect();
        MemoryTrace { folders }
    }

    /// `rmdir` semantics: a folder that holds anything stays.
    fn clean(&self) {
        for (dir, existed, memory_existed) in &self.folders {
            if !memory_existed {
                let _ = fs::remove_dir(dir.join("memory"));
            }
            if !existed {
                let _ = fs::remove_dir(dir);
            }
        }
    }
}

/// The Claude Code engine: the program to run and the caller's environment (of which a worker
/// gets only what [`worker_env`] copies).
pub struct ClaudeCodeEngine {
    pub claude: PathBuf,
    pub parent: Env,
}

/// Reads `source` line by line to its end: each non-empty line goes to the log, then to `tx`.
fn pump<R: Read + Send + 'static>(
    source: R,
    log: Arc<Mutex<File>>,
    tx: mpsc::Sender<String>,
) {
    thread::spawn(move || {
        let mut reader = BufReader::new(source);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&buf);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                continue;
            }
            if let Ok(mut file) = log.lock() {
                let _ = writeln!(file, "{line}");
            }
            if tx.send(line.to_string()).is_err() {
                break;
            }
        }
    });
}

impl Engine for ClaudeCodeEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::ClaudeCode
    }

    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String> {
        let settings_path = settings::write_settings(&job.run_dir, &settings::run_settings(job))
            .map_err(|e| format!("cannot write the run settings: {e}"))?;
        let mut leftovers = vec![settings_path.clone()];
        leftovers.extend(job.mcp_config.clone());
        let fail = |what: String, leftovers: &[PathBuf]| {
            remove_files(leftovers);
            Err(what)
        };

        let log = match OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&job.log)
        {
            Ok(f) => Arc::new(Mutex::new(f)),
            Err(e) => return fail(format!("cannot open the run log: {e}"), &leftovers),
        };

        let memory = MemoryTrace::before(&self.parent, &job.folder);
        let mut cmd = Command::new(&self.claude);
        cmd.args(argv(job, &settings_path))
            .current_dir(&job.folder)
            .env_clear()
            .envs(worker_env(&self.parent).iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        sys::new_session(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return fail(
                    format!("cannot start {}: {e}", self.claude.display()),
                    &leftovers,
                );
            }
        };
        let pid = child.id();

        // The brief goes in from a thread, so a worker that reads late cannot block the caller.
        if let Some(mut stdin) = child.stdin.take() {
            let brief = job.brief.clone();
            thread::spawn(move || {
                let _ = stdin.write_all(brief.as_bytes());
            });
        }
        let (tx, rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            pump(out, Arc::clone(&log), tx.clone());
        }
        if let Some(err) = child.stderr.take() {
            pump(err, log, tx);
        }
        Ok(Box::new(ClaudeRun {
            child,
            pid,
            rx,
            code: None,
            group_ended: false,
            leftovers,
            memory,
        }))
    }
}

fn remove_files(files: &[PathBuf]) {
    for f in files {
        let _ = fs::remove_file(f);
    }
}

/// One running worker.
struct ClaudeRun {
    child: Child,
    pid: u32,
    rx: Receiver<String>,
    /// The exit code, once the worker is reaped (a signal `n` gives `-n`).
    code: Option<i32>,
    /// Whether the group was sent a kill already.
    group_ended: bool,
    /// The run's settings file and `mcp.json`: deleted when the worker ends.
    leftovers: Vec<PathBuf>,
    memory: MemoryTrace,
}

impl ClaudeRun {
    /// Ends the group once: the worker is not reaped yet, so its id cannot be another process's.
    fn end_group(&mut self) {
        if !self.group_ended {
            self.group_ended = true;
            sys::kill_group(self.pid);
        }
    }

    /// Reaps the worker, deletes the files of the run and clears the trace it left in the config
    /// folder. Returns the exit code.
    fn reap(&mut self) -> i32 {
        let code = match self.child.wait() {
            Ok(status) => status
                .code()
                .or_else(|| status.signal().map(|s| -s))
                .unwrap_or(-1),
            Err(_) => -1,
        };
        remove_files(&self.leftovers);
        self.memory.clean();
        self.code = Some(code);
        code
    }

    /// The output ended: wait a little for the worker to follow, end it if it does not, reap it.
    fn finish(&mut self) -> i32 {
        let deadline = Instant::now() + END_GRACE;
        while !self.group_ended && Instant::now() < deadline {
            match sys::exited(self.pid) {
                Ok(false) => thread::sleep(Duration::from_millis(20)),
                _ => break,
            }
        }
        self.end_group();
        self.reap()
    }
}

impl EngineRun for ClaudeRun {
    fn next(&mut self, window: Duration) -> Next {
        if let Some(code) = self.code {
            return Next::Ended(code);
        }
        let now = Instant::now();
        let deadline = now
            .checked_add(window)
            .unwrap_or(now + Duration::from_secs(365 * 24 * 3600));
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(left.min(TICK)) {
                Ok(line) => return Next::Event(parse_line(&line)),
                Err(RecvTimeoutError::Disconnected) => return Next::Ended(self.finish()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // A worker that ended while something it started still holds the output open: end
            // the group, so the output closes and the end is reported.
            if !self.group_ended && sys::exited(self.pid).unwrap_or(true) {
                self.end_group();
            }
            if Instant::now() >= deadline {
                return Next::Silent;
            }
        }
    }

    fn stop(&mut self) {
        if self.code.is_none() {
            self.end_group();
            self.reap();
        }
    }
}

impl Drop for ClaudeRun {
    fn drop(&mut self) {
        self.stop();
    }
}
