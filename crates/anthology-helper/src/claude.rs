//! The Claude Code engine: writes the run settings, builds the command line, runs `claude -p` in
//! its own process group and ends it, with everything it started, on request.
//!
//! The worker gets a small, fixed environment (see [`worker_env`]) and a per-run settings file
//! (see [`crate::settings`]); the brief goes on its standard input. Each output line, from the
//! standard output and the standard error alike, is appended to the run's log and handed to the
//! caller as an event. No cap of any kind is set: only the caller's stall detection ends a hung
//! worker.
//!
//! # What the caller must do (Task 20)
//!
//! - Install `anthology_core::sys::catch_termination` and call [`EngineRun::stop`] on `SIGTERM`
//!   and `SIGINT`. Dropping a run stops it too, but a signal ends the process without a drop.
//! - Call [`sweep_stale`] once when a helper starts. `SIGKILL` cannot be caught: a helper killed
//!   that way leaves a worker group running and a `worker.pgid` record in its run folder, and the
//!   sweep ends the groups of records whose helper is gone.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::{Env, git, paths, sys};

use crate::config::EngineKind;
use crate::engine::{Engine, EngineJob, EngineRun, Event, Next};
use crate::pgid;
use crate::settings::{self, disallowed_tools, skills_named};
use crate::stream::parse_line;

pub use crate::pgid::sweep_stale;

/// What the init event's `apiKeySource` shows when the key came from our `apiKeyHelper` script.
/// Measured on Claude Code 2.1.332, fake endpoint and live: `apiKeyHelper`. A plain user
/// `claude -p` shows `none`, and a saved plan login shows `claude.ai`, so a different value means
/// the run is not using the helper's key.
pub const EXPECTED_API_KEY_SOURCE: &str = "apiKeyHelper";

/// The only names a worker gets from the caller's environment. `DOCKER_HOST` and `DOCKER_CONTEXT`
/// are not among them: the test wrapper owns the Docker variables.
const KEPT_VARS: [&str; 9] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "LANG",
    "LC_ALL",
    "CLAUDE_CONFIG_DIR",
];

/// The kept names whose value is a path: copied only when it is absolute, because a relative one
/// would resolve against the job folder.
const PATH_VARS: [&str; 4] = ["HOME", "SHELL", "TMPDIR", "CLAUDE_CONFIG_DIR"];

/// How often `next` looks whether the worker has ended while it waits for output.
const TICK: Duration = Duration::from_millis(50);
/// How long `next` waits, after the output ended, for the worker itself to end, before it ends it.
const END_GRACE: Duration = Duration::from_secs(2);
/// The longest output line that is kept: 4 MiB. A longer one becomes a marker line.
const MAX_LINE: usize = 4 * 1024 * 1024;
/// The longest project folder name Claude Code uses as it is; a longer key is cut here and ends
/// with `-` and a hash.
const MAX_KEY: usize = 200;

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
/// keeps its absolute entries only; `HOME`, `SHELL`, `TMPDIR` and `CLAUDE_CONFIG_DIR` are copied
/// only when absolute), plus the three variables every run sets. Nothing else is copied, so no
/// secret, no gateway setting and no `ANTHOLOGY_HOST_MODE` reaches the worker.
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
        } else if !PATH_VARS.contains(&name) || Path::new(value).is_absolute() {
            out = out.with_os(name, value);
        }
    }
    out.with("ENABLE_TOOL_SEARCH", "true")
        .with("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1")
        .with("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1")
}

/// The command line after the program name. The brief goes on standard input.
///
/// `--disable-slash-commands` is passed unless the filter names a skill: with it, no skill loads,
/// so a named skill could never run. Without it, a brief that starts with `/` would run a command
/// instead of being a brief, which is why `start` refuses such a brief then.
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
    if !skills_named(&job.filter) {
        push(OsStr::new("--disable-slash-commands"));
    }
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

/// Whether the project folder `name` is the one for `key`: the key itself, or, for a key longer
/// than `MAX_KEY`, a name that starts with its first `MAX_KEY` characters and a `-` (the rest is a
/// hash).
fn key_matches(key: &str, name: &str) -> bool {
    if key.len() > MAX_KEY {
        name.starts_with(&format!("{}-", &key[..MAX_KEY]))
    } else {
        name == key
    }
}

/// The project folders of one working folder, and which of them hold a `memory` folder.
type Snapshot = BTreeMap<PathBuf, bool>;

/// What `claude -p` leaves behind in every working folder, even with session persistence off: an
/// empty `<config>/projects/<key>/memory/` folder (ruling R6).
///
/// The first run in a working folder records what is there; the last one to end removes what the
/// runs made, and only while empty (`rmdir`). Runs in one folder at the same time share that
/// record, so none of them removes a folder that another one uses.
struct MemoryTrace {
    id: String,
    projects: PathBuf,
    keys: Vec<String>,
    left: bool,
}

/// Per working folder: the runs that are active in this process, and the snapshot of the first.
static ACTIVE: Mutex<BTreeMap<String, (usize, Snapshot)>> = Mutex::new(BTreeMap::new());

impl MemoryTrace {
    fn enter(parent: &Env, folder: &Path) -> MemoryTrace {
        let projects = paths::config_dir(parent).join("projects");
        // Claude Code may key on the folder as given or on its real path: watch both.
        let mut keys = vec![project_key(folder)];
        if let Ok(real) = fs::canonicalize(folder) {
            let key = project_key(&real);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let trace = MemoryTrace {
            id: format!("{}|{}", projects.display(), keys.join("|")),
            projects,
            keys,
            left: false,
        };
        let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = active
            .entry(trace.id.clone())
            .or_insert_with(|| (0, trace.scan()));
        slot.0 += 1;
        drop(active);
        trace
    }

    /// The project folders that belong to the working folder now, and whether each has `memory`.
    fn scan(&self) -> Snapshot {
        let mut found = Snapshot::new();
        let Ok(entries) = fs::read_dir(&self.projects) else {
            return found;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if self.keys.iter().any(|k| key_matches(k, &name)) {
                let dir = entry.path();
                let memory = dir.join("memory").exists();
                found.insert(dir, memory);
            }
        }
        found
    }

    fn clean(&self, before: &Snapshot) {
        for (dir, memory_now) in self.scan() {
            match before.get(&dir) {
                Some(true) => {}
                Some(false) => {
                    if memory_now {
                        let _ = fs::remove_dir(dir.join("memory"));
                    }
                }
                None => {
                    let _ = fs::remove_dir(dir.join("memory"));
                    let _ = fs::remove_dir(&dir);
                }
            }
        }
    }

    /// This run is over. The last run of the working folder to leave cleans up.
    fn leave(&mut self) {
        if std::mem::replace(&mut self.left, true) {
            return;
        }
        let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(slot) = active.get_mut(&self.id) else {
            return;
        };
        slot.0 -= 1;
        if slot.0 == 0
            && let Some((_, before)) = active.remove(&self.id)
        {
            self.clean(&before);
        }
    }
}

impl Drop for MemoryTrace {
    fn drop(&mut self) {
        self.leave();
    }
}

/// The Claude Code engine: the program to run and the caller's environment (of which a worker
/// gets only what [`worker_env`] copies).
pub struct ClaudeCodeEngine {
    pub claude: PathBuf,
    pub parent: Env,
}

/// Which stream of the worker a line came from.
#[derive(Clone, Copy)]
enum Source {
    Stdout,
    Stderr,
}

/// What one read of a line gave.
enum Line {
    End,
    /// A line, in the buffer.
    Text,
    /// A line longer than `MAX_LINE`, skipped; its length in bytes.
    TooLong(usize),
}

/// Reads one line into `buf` (cleared first), keeping at most `MAX_LINE` bytes: a longer line is
/// read to its end and dropped.
fn read_line<R: BufRead>(r: &mut R, buf: &mut Vec<u8>) -> io::Result<Line> {
    buf.clear();
    let mut total = 0usize;
    let mut over = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(match (total, over) {
                (0, _) => Line::End,
                (n, true) => Line::TooLong(n),
                (_, false) => Line::Text,
            });
        }
        let (take, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        total += take;
        if !over {
            if buf.len() + take > MAX_LINE {
                over = true;
                buf.clear();
            } else {
                buf.extend_from_slice(&chunk[..take]);
            }
        }
        r.consume(take);
        if done {
            return Ok(if over {
                Line::TooLong(total)
            } else {
                Line::Text
            });
        }
    }
}

/// Reads `source` line by line to its end: each non-empty line goes to the log, then to `tx`, tagged
/// with the stream it came from (`from`). A
/// line over `MAX_LINE` becomes one `line_too_long` system line, so the caller sees that the
/// worker is alive and what it said was not kept.
fn pump<R: Read + Send + 'static>(
    source: R,
    log: Arc<Mutex<File>>,
    from: Source,
    tx: mpsc::Sender<(Source, String)>,
) -> io::Result<()> {
    thread::Builder::new()
        .name("claude-output".to_string())
        .spawn(move || {
            let mut reader = BufReader::new(source);
            let mut buf = Vec::new();
            loop {
                let line = match read_line(&mut reader, &mut buf) {
                    Ok(Line::End) | Err(_) => break,
                    Ok(Line::Text) => String::from_utf8_lossy(&buf)
                        .trim_end_matches(['\n', '\r'])
                        .to_string(),
                    Ok(Line::TooLong(n)) => format!(
                        "{{\"type\":\"system\",\"subtype\":\"line_too_long\",\"bytes\":{n}}}"
                    ),
                };
                if line.is_empty() {
                    continue;
                }
                if let Ok(mut file) = log.lock() {
                    let _ = writeln!(file, "{line}");
                }
                if tx.send((from, line)).is_err() {
                    break;
                }
            }
        })
        .map(|_| ())
}

/// The folders a set of allow rules grants access to: the `<path>` of every `Tool(//<path>/**)`.
fn rule_folders(rules: &[String]) -> Vec<PathBuf> {
    rules
        .iter()
        .filter_map(|rule| {
            let open = rule.find('(')?;
            let inner = rule[open + 1..].strip_suffix(')')?;
            let path = inner.strip_prefix("//")?.strip_suffix("/**")?;
            Some(PathBuf::from(format!("/{path}")))
        })
        .collect()
}

/// The checks `start` makes before it writes or runs anything.
fn check_job(job: &EngineJob) -> Result<(), String> {
    if skills_named(&job.filter) && job.brief.trim_start().starts_with('/') {
        return Err(
            "the brief starts with `/`: with a skill named, Claude Code would run it as a command"
                .to_string(),
        );
    }
    let lists = [&job.filter.allowed_tools, &job.filter.disallowed_tools];
    if let Some(rule) = lists
        .iter()
        .flat_map(|l| l.iter())
        .find(|r| r.contains(','))
    {
        return Err(format!(
            "the rule `{rule}` holds a comma, which the comma list of tools on the command line cannot carry"
        ));
    }
    let run = fs::canonicalize(&job.run_dir).map_err(|e| {
        format!(
            "the run folder {} is not usable: {e}",
            job.run_dir.display()
        )
    })?;
    let mut reach = vec![job.folder.clone()];
    reach.extend(rule_folders(&job.filter.allow_rules));
    reach.extend(rule_folders(&job.filter.allowed_tools));
    for folder in reach {
        if let Ok(real) = fs::canonicalize(&folder)
            && run.starts_with(&real)
        {
            return Err(format!(
                "the run folder {} is inside {}, which the worker may use",
                job.run_dir.display(),
                folder.display()
            ));
        }
    }
    Ok(())
}

impl Engine for ClaudeCodeEngine {
    fn kind(&self) -> EngineKind {
        EngineKind::ClaudeCode
    }

    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String> {
        check_job(job)?;
        let settings_path = settings::write_settings(&job.run_dir, &settings::run_settings(job))
            .map_err(|e| format!("cannot write the run settings: {e}"))?;
        let record = job.run_dir.join(pgid::RECORD);
        let mut leftovers = vec![settings_path.clone(), record.clone()];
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
        // The worker writes its own group into this file before it runs its program.
        let _ = fs::remove_file(&record);
        let record_file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&record)
        {
            Ok(f) => f,
            Err(e) => return fail(format!("cannot create the worker record: {e}"), &leftovers),
        };

        let memory = MemoryTrace::enter(&self.parent, &job.folder);
        let mut cmd = Command::new(&self.claude);
        cmd.args(argv(job, &settings_path))
            .current_dir(&job.folder)
            .env_clear()
            .envs(worker_env(&self.parent).iter())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        sys::new_session(&mut cmd);
        sys::announce_group(&mut cmd, record_file.as_raw_fd());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return fail(
                    format!("cannot start {}: {e}", self.claude.display()),
                    &leftovers,
                );
            }
        };
        drop(record_file);
        let pid = child.id();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let (tx, rx) = mpsc::channel();

        // From here the run owns the worker: any failure below drops it, which ends the group.
        let run = ClaudeRun {
            child,
            pid,
            rx,
            code: None,
            group_ended: false,
            leftovers,
            memory,
        };
        let _ = pgid::write_full(&job.run_dir, pid);

        // The brief goes in from a thread, so a worker that reads late cannot block the caller.
        let brief = job.brief.clone();
        let threads = (|| -> io::Result<()> {
            if let Some(mut stdin) = stdin {
                thread::Builder::new()
                    .name("claude-brief".to_string())
                    .spawn(move || {
                        let _ = stdin.write_all(brief.as_bytes());
                    })?;
            }
            if let Some(out) = stdout {
                pump(out, Arc::clone(&log), Source::Stdout, tx.clone())?;
            }
            if let Some(err) = stderr {
                pump(err, log, Source::Stderr, tx)?;
            }
            Ok(())
        })();
        match threads {
            Ok(()) => Ok(Box::new(run)),
            Err(e) => Err(format!("cannot start a thread for the worker: {e}")),
        }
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
    rx: Receiver<(Source, String)>,
    /// The exit code, once the worker is reaped (a signal `n` gives `-n`).
    code: Option<i32>,
    /// Whether the group was sent a kill already.
    group_ended: bool,
    /// The run's settings file, `mcp.json` and worker record: deleted when the worker ends.
    leftovers: Vec<PathBuf>,
    memory: MemoryTrace,
}

impl ClaudeRun {
    /// Ends the worker's group once, and the groups of what it started: the worker is not reaped
    /// yet, so its id cannot be another process's. Claude Code's Bash tool runs each shell in a
    /// group of its own, which the kill of the worker's group does not reach.
    fn end_group(&mut self) {
        if !self.group_ended {
            self.group_ended = true;
            let below = pgid::groups_below(self.pid);
            sys::kill_group(self.pid);
            for group in below {
                sys::kill_group(group);
            }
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
        self.memory.leave();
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
                Ok((Source::Stdout, line)) => return Next::Event(parse_line(&line)),
                // Anything on stderr (a hook, an MCP server) shows the worker is alive and is logged,
                // but is never read as a stream event: it could pose as an API error.
                Ok((Source::Stderr, _)) => return Next::Event(Event::Other),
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
