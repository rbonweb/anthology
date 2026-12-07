//! The test container: a job's tests run in Docker, on the job folder only.
//!
//! The container has no network, no capabilities, no Docker socket and no environment of ours; the
//! same options as the `run-tests` wrapper in the run folder. [`DockerTests`] stops a run that
//! prints nothing for the stall time, and a job whose tests hang ends as failed instead of never.

use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anthology_core::{Env, sys};

/// How many characters of the end of the output a result keeps.
pub const TAIL_CHARS: usize = 8000;

/// The most bytes the output buffer holds before it is cut back to `4 * TAIL_CHARS` (a character is
/// at most four bytes, so the last [`TAIL_CHARS`] characters always fit in what is kept).
const KEEP_BYTES: usize = 4 * TAIL_CHARS;

/// How long `docker rm -f` of a stalled container may take.
const REMOVE_TIME: Duration = Duration::from_secs(30);

/// How often a run that can be canceled looks at its flag.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// The refusal for a job folder owned by root, from the test run and from the worker's wrapper.
const ROOT_OWNED: &str = "refused: the job folder belongs to root";

/// What to run: a shell command, in this image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestSpec {
    pub command: String,
    pub image: String,
}

/// How a test run ended. `tail` holds the last [`TAIL_CHARS`] characters of its output.
///
/// `refused` is set when the tests did not start: the runner refused them (see [`check_inputs`] and
/// [`container_gid`]), or the folder or Docker was not there. No test ran, so none failed, and a
/// retry would end the same way. `tail` then holds the reason: a refusal starts with `refused: `.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestOutcome {
    pub passed: bool,
    pub stalled: bool,
    pub refused: bool,
    pub tail: String,
}

/// Runs a job's tests in `folder`. A run that prints nothing for `stall` is stopped.
pub trait TestRunner {
    /// The owner and groups of `folder`, which its container's `--user` comes from. The job runner
    /// asks before any worker starts, for the `run-tests` wrapper it writes.
    fn ids(&self, folder: &Path) -> io::Result<Ids> {
        folder_ids(folder)
    }

    fn run(&self, folder: &Path, spec: &TestSpec, stall: Duration) -> TestOutcome;

    /// [`run`](TestRunner::run), and a run is stopped (its container removed) soon after `cancel`
    /// is set. It then comes back as not passed and not stalled. The stall timer is unchanged and
    /// no other time limit is added. A runner that cannot be stopped keeps this default, which
    /// waits for the run to end.
    fn run_cancellable(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        _cancel: &AtomicBool,
    ) -> TestOutcome {
        self.run(folder, spec, stall)
    }

    /// The run of a job: [`run_cancellable`](TestRunner::run_cancellable) when the job has a cancel
    /// flag, [`run`](TestRunner::run) when it has none. A runner that starts containers labels
    /// them with `anthology-helper-run=<run_id>`, so the job can find and kill them.
    fn run_for_job(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        cancel: Option<&AtomicBool>,
        _run_id: &str,
    ) -> TestOutcome {
        match cancel {
            Some(cancel) => self.run_cancellable(folder, spec, stall, cancel),
            None => self.run(folder, spec, stall),
        }
    }
}

/// The arguments of `docker` for one test run, from `run` on: the options of the `run-tests`
/// wrapper, then the image and `sh -c <command>`. Only `folder` is mounted, at `/w`. A run of a
/// job (`run_id`) carries the label `anthology-helper-run=<run_id>`, the one the job runner kills
/// by.
pub fn test_args(
    folder: &Path,
    spec: &TestSpec,
    uid: u32,
    gid: u32,
    name: &str,
    run_id: Option<&str>,
) -> Vec<String> {
    let label = run_id.map(|id| format!("anthology-helper-run={id}"));
    [
        "run",
        "--rm",
        "--name",
        name,
        "--label",
        label.as_deref().unwrap_or("anthology-helper-test=1"),
        "--network",
        "none",
        "--user",
        &format!("{uid}:{gid}"),
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--pids-limit",
        "512",
        "--memory",
        "2g",
        "-v",
        &format!("{}:/w", folder.display()),
        "-w",
        "/w",
        &spec.image,
        "sh",
        "-c",
        &spec.command,
    ]
    .map(String::from)
    .into()
}

/// Refuses what would change the meaning of the `docker run` line: an image that starts with `-`
/// (it would be read as an option), a folder whose name holds `:` or `,` (the `-v` value would be
/// read as another mount or option), and a job folder owned by root (the container would run as
/// root).
pub fn check_inputs(folder: &Path, spec: &TestSpec, uid: u32) -> Result<(), String> {
    if spec.image.is_empty() || spec.image.starts_with('-') {
        return Err("refused: the image name is empty or starts with -".to_string());
    }
    let Some(folder) = folder.to_str() else {
        return Err("refused: the job folder is not valid UTF-8".to_string());
    };
    if folder.contains([':', ',']) {
        return Err("refused: the job folder name holds : or ,".to_string());
    }
    if uid == 0 {
        return Err(ROOT_OWNED.to_string());
    }
    Ok(())
}

/// The group the test container runs with: the job folder's group, `folder_gid`. A folder in
/// the root group (on macOS everything under `/tmp` is in `wheel`, gid 0) runs with the user's own
/// group, `user_gid`, instead. It is refused only when that is root's too: the container would then
/// run with group 0. The user check is in [`check_inputs`].
pub fn container_gid(folder_gid: u32, user_gid: u32) -> Result<u32, String> {
    match (folder_gid, user_gid) {
        (0, 0) => Err("refused: the job folder belongs to the root group".to_string()),
        (0, own) => Ok(own),
        (gid, _) => Ok(gid),
    }
}

/// The owner and group of a job folder, and the group the user runs with: what the container's
/// `--user` is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ids {
    pub uid: u32,
    pub gid: u32,
    pub user_gid: u32,
}

impl Ids {
    /// The `uid` and group the container runs with (see [`container_gid`]). A folder owned by
    /// root is refused, as in [`check_inputs`]: the container would run as root.
    pub fn container(&self) -> Result<(u32, u32), String> {
        if self.uid == 0 {
            return Err(ROOT_OWNED.to_string());
        }
        container_gid(self.gid, self.user_gid).map(|gid| (self.uid, gid))
    }
}

/// The [`Ids`] of the real folder `folder`, and the process's own group.
pub fn folder_ids(folder: &Path) -> io::Result<Ids> {
    let meta = folder.metadata()?;
    Ok(Ids {
        uid: meta.uid(),
        gid: meta.gid(),
        user_gid: sys::getgid(),
    })
}

/// The real Docker. `env` is the whole environment `docker` gets. `ids` says who owns a job folder
/// ([`folder_ids`] outside tests).
#[derive(Clone, Debug)]
pub struct DockerTests {
    pub docker: PathBuf,
    pub env: Env,
    pub ids: fn(&Path) -> io::Result<Ids>,
}

impl TestRunner for DockerTests {
    fn ids(&self, folder: &Path) -> io::Result<Ids> {
        (self.ids)(folder)
    }

    fn run(&self, folder: &Path, spec: &TestSpec, stall: Duration) -> TestOutcome {
        self.run_for(folder, spec, stall, None, None)
    }

    fn run_cancellable(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        cancel: &AtomicBool,
    ) -> TestOutcome {
        self.run_for(folder, spec, stall, Some(cancel), None)
    }

    fn run_for_job(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        cancel: Option<&AtomicBool>,
        run_id: &str,
    ) -> TestOutcome {
        self.run_for(folder, spec, stall, cancel, Some(run_id))
    }
}

impl DockerTests {
    /// One run: stopped after `stall` of silence and, when `cancel` is given, soon after it is set.
    /// A job's run (`run_id`) is labeled with it.
    fn run_for(
        &self,
        folder: &Path,
        spec: &TestSpec,
        stall: Duration,
        cancel: Option<&AtomicBool>,
        run_id: Option<&str>,
    ) -> TestOutcome {
        // Every way out before the tests run is a refusal: nothing was tested, so nothing failed,
        // and a retry would end the same way.
        let refused = |why: String| TestOutcome {
            passed: false,
            stalled: false,
            refused: true,
            tail: why,
        };
        // The folder as the wrapper takes it: the real path, owned by the user who runs the job.
        let Ok(folder) = folder.canonicalize() else {
            return refused("the job folder is missing".to_string());
        };
        let Ok(ids) = (self.ids)(&folder) else {
            return refused("the job folder cannot be read".to_string());
        };
        let (uid, gid) = match check_inputs(&folder, spec, ids.uid).and_then(|()| ids.container()) {
            Ok(user) => user,
            Err(why) => return refused(why),
        };
        let name = container_name();
        let args = test_args(&folder, spec, uid, gid, &name, run_id);

        let Ok((mut reader, writer)) = std::io::pipe() else {
            return refused("could not open a pipe for the test output".to_string());
        };
        let Ok(second) = writer.try_clone() else {
            return refused("could not open a pipe for the test output".to_string());
        };
        let mut cmd = Command::new(&self.docker);
        cmd.args(&args)
            .env_clear()
            .envs(self.env.iter())
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(second);
        // Its own process group, so the whole of it can be stopped.
        sys::new_session(&mut cmd);
        let spawned = cmd.spawn();
        // The pipe ends when the child's copies close: ours must go first.
        drop(cmd);
        let mut child = match spawned {
            Ok(child) => child,
            Err(e) => return refused(format!("could not start docker: {e}")),
        };

        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = reader.read(&mut buf) {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });

        let mut kept: Vec<u8> = Vec::new();
        let mut stalled = false;
        let mut canceled = false;
        let mut last_output = Instant::now();
        loop {
            if cancel.is_some_and(|c| c.load(Ordering::SeqCst)) {
                canceled = true;
                // The child is not reaped yet, so its group id is still its own.
                sys::kill_group(child.id());
                break;
            }
            // With a cancel flag the wait is cut into short turns, so the flag is seen; the stall
            // time is still counted from the last output.
            let left = stall.saturating_sub(last_output.elapsed());
            let wait = if cancel.is_some() {
                left.min(CANCEL_POLL)
            } else {
                left
            };
            match rx.recv_timeout(wait) {
                Ok(chunk) => {
                    last_output = Instant::now();
                    kept.extend_from_slice(&chunk);
                    if kept.len() > 2 * KEEP_BYTES {
                        kept.drain(..kept.len() - KEEP_BYTES);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) if last_output.elapsed() < stall => {}
                Err(RecvTimeoutError::Timeout) => {
                    // Silent for the stall time. A child that already ended only left a process
                    // behind that holds the pipe: that is no stall.
                    stalled = !sys::exited(child.id()).unwrap_or(false);
                    // The child is not reaped yet, so its group id is still its own.
                    sys::kill_group(child.id());
                    break;
                }
            }
        }
        let status = child.wait();
        let passed = !stalled && !canceled && status.is_ok_and(|s| s.success());
        // A run that did not pass may have left its container behind (docker killed, a client that
        // died before the daemon heard it): it is removed by name, whatever the reason.
        if !passed {
            self.remove(&name);
        }
        TestOutcome {
            passed,
            stalled,
            refused: false,
            tail: last_chars(&kept),
        }
    }
}

impl DockerTests {
    /// `docker rm -f <name>`: the process group is gone, but the container may still run.
    fn remove(&self, name: &str) {
        let mut cmd = Command::new(&self.docker);
        cmd.args(["rm", "-f", name])
            .env_clear()
            .envs(self.env.iter())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        sys::new_session(&mut cmd);
        if let Ok(child) = cmd.spawn() {
            wait_or_kill(child, REMOVE_TIME);
        }
    }
}

/// Waits for `child` for at most `limit`, then kills its group.
fn wait_or_kill(mut child: Child, limit: Duration) {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    sys::kill_group(child.id());
    let _ = child.wait();
}

/// The last [`TAIL_CHARS`] characters of `bytes`, read as text.
fn last_chars(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let skip = text.chars().count().saturating_sub(TAIL_CHARS);
    text.chars().skip(skip).collect()
}

/// A container name no other run of this machine has: the process id, the time and a count.
fn container_name() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!(
        "anthology-helper-test-{}-{nanos}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    )
}
