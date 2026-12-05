//! Worktrees for helper jobs: one branch and one folder per attempt.
//!
//! A `write` job works in `<repo>/.claude/worktrees/helper-<run_id>-a<n>` on the branch
//! `helper/<run_id>-a<n>`. [`discard`] removes both.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anthology_core::Env;
use anthology_core::git::{Git, GitOut, TimedGit};

/// A worktree is checked out file by file: more time than a status call.
const GIT_TIME: Duration = Duration::from_secs(120);

/// The longest part of git's own message that an error carries.
const MESSAGE_CAP: usize = 300;

/// A run id: `<yyyymmddThhmmss>-<pid>-<4 hex digits>`, the time in UTC. The hex digits come from
/// the process's random hash seed, so two runs started in the same second by one process differ.
pub fn new_run_id(now: i64, pid: u32) -> String {
    let (year, month, day) = civil_from_days(now.div_euclid(86_400));
    let secs = now.rem_euclid(86_400);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_i64(now);
    hasher.write_u32(pid);
    let salt = hasher.finish() & 0xffff;
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}-{pid}-{salt:04x}",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

/// The proleptic Gregorian date of a day count since 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Adds a worktree for attempt `attempt` of `run_id` on a new branch cut from `base`. Returns the
/// folder and the branch name.
pub fn create(
    env: &Env,
    repo: &Path,
    run_id: &str,
    attempt: u32,
    base: &str,
) -> Result<(PathBuf, String), String> {
    let branch = format!("helper/{run_id}-a{attempt}");
    let path = repo
        .join(".claude")
        .join("worktrees")
        .join(format!("helper-{run_id}-a{attempt}"));
    let path_arg = path
        .to_str()
        .ok_or("the worktree folder is not valid UTF-8")?;
    git(
        env,
        repo,
        &["worktree", "add", "-b", &branch, path_arg, base],
    )?;
    Ok((path, branch))
}

/// Removes the worktree folder (whatever the worker left in it) and then its branch. Only a
/// `helper/` branch is deleted.
pub fn discard(env: &Env, repo: &Path, path: &Path, branch: &str) -> Result<(), String> {
    if !branch.starts_with("helper/") {
        return Err("refused: only a helper/ branch is deleted".to_string());
    }
    let path_arg = path
        .to_str()
        .ok_or("the worktree folder is not valid UTF-8")?;
    git(env, repo, &["worktree", "remove", "--force", path_arg])?;
    git(env, repo, &["branch", "-D", branch])?;
    Ok(())
}

/// Runs `git <args>` in `cwd`: its output, or the reason it failed.
fn git(env: &Env, cwd: &Path, args: &[&str]) -> Result<GitOut, String> {
    let git = TimedGit { timeout: GIT_TIME };
    let Some(done) = git.run(env, cwd, args) else {
        return Err(format!(
            "git {} did not run or did not finish",
            args.first().unwrap_or(&"")
        ));
    };
    if done.code != 0 {
        return Err(format!(
            "git {} failed: {}",
            args.first().unwrap_or(&""),
            git_message(&done)
        ));
    }
    Ok(done)
}

/// What git said on stderr, cut short, on one line, with control characters written as escapes: a
/// file name inside it is text from the repo, and the model reads our messages.
pub(crate) fn git_message(done: &GitOut) -> String {
    let text = String::from_utf8_lossy(&done.stderr);
    text.trim()
        .chars()
        .take(MESSAGE_CAP)
        .flat_map(|c| match c {
            '\n' => vec![' '],
            c if c.is_control() => c.escape_default().collect(),
            c => vec![c],
        })
        .collect()
}
