//! Worktrees for helper jobs: one branch and one folder per attempt.
//!
//! A `write` job works in `<repo>/.claude/worktrees/helper-<run_id>-a<n>` on the branch
//! `helper/<run_id>-a<n>`. [`discard`] removes both.
//!
//! The worker (and the test container, which mounts the folder) can write everything inside the
//! folder, including its `.git` file. Nothing here or in [`crate::commit`] trusts that file: the
//! worktree's own git directory, `<repo>/.git/worktrees/<name>`, lies outside the folder, and
//! [`create`] hands its path back so later git calls name it with `--git-dir`.
//!
//! Every git call here runs with no hooks, the identity from config only, and a minimal
//! environment ([`git_env`]).

use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anthology_core::Env;
use anthology_core::git::{Git, GitOut, TimedGit};

/// A worktree is checked out file by file: more time than a status call.
const GIT_TIME: Duration = Duration::from_secs(120);

/// The longest part of git's own message that an error carries.
const MESSAGE_CAP: usize = 300;

/// The `-c` options of every git call of the helper: no hooks (a hook is code the worker may have
/// written, run on the host with network access), and no identity guessed from the host name.
pub(crate) const SAFE_CONFIG: [&str; 4] = [
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "user.useConfigOnly=true",
];

/// The variables git is given: where to find programs, who the user is, the user's own git
/// identity and config locations, and what signing needs. Nothing else of the caller's
/// environment (no `GIT_CONFIG_COUNT`, `GIT_EXEC_PATH`, `GIT_SSH_COMMAND`, `GIT_EXTERNAL_DIFF`).
pub(crate) fn git_env(env: &Env) -> Env {
    const KEEP: [&str; 18] = [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "LANG",
        "LC_ALL",
        "TZ",
        "XDG_CONFIG_HOME",
        "GNUPGHOME",
        "GPG_TTY",
        "SSH_AUTH_SOCK",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
    ];
    let mut out = Env::default();
    for key in KEEP {
        if let Some(value) = env.get_os(key) {
            out = out.with_os(key, value);
        }
    }
    out
}

/// A worktree made by [`create`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    /// The job folder: `<repo>/.claude/worktrees/helper-<run_id>-a<n>`.
    pub path: PathBuf,
    /// The branch checked out in it: `helper/<run_id>-a<n>`.
    pub branch: String,
    /// The worktree's own git directory, `<repo>/.git/worktrees/<name>`, outside the folder.
    pub git_dir: PathBuf,
    /// The commit the branch was cut from, as a full sha.
    pub base_sha: String,
}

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

/// True when `id` has the shape [`new_run_id`] makes.
fn valid_run_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    let [stamp, pid, salt] = parts[..] else {
        return false;
    };
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    stamp.len() == 15
        && stamp.is_ascii()
        && digits(&stamp[..8])
        && stamp.as_bytes()[8] == b'T'
        && digits(&stamp[9..])
        && (1..=10).contains(&pid.len())
        && digits(pid)
        && salt.len() == 4
        && salt.bytes().all(|b| b.is_ascii_hexdigit())
}

/// True when `s` is a full object name: 40 or 64 lower-case hex digits.
pub(crate) fn valid_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Adds a worktree for attempt `attempt` of `run_id` on a new branch cut from `base`.
///
/// `run_id` must have the shape of [`new_run_id`]. `base` is a commit name that does not start with
/// `-`; it is resolved to a sha first, and the branch is cut from that sha.
pub fn create(
    env: &Env,
    repo: &Path,
    run_id: &str,
    attempt: u32,
    base: &str,
) -> Result<Worktree, String> {
    if !valid_run_id(run_id) {
        return Err("refused: the run id has the wrong shape".to_string());
    }
    if base.is_empty()
        || base.starts_with('-')
        || base.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("refused: the base is empty, starts with -, or holds whitespace".to_string());
    }
    let env = git_env(env);
    let resolved = git(
        &env,
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{base}^{{commit}}"),
        ],
    )
    .map_err(|_| "refused: the base is not a commit of the repo".to_string())?;
    let base_sha = String::from_utf8_lossy(&resolved.stdout).trim().to_string();
    if !valid_sha(&base_sha) {
        return Err("refused: the base did not resolve to a commit".to_string());
    }

    let branch = format!("helper/{run_id}-a{attempt}");
    let path = repo
        .join(".claude")
        .join("worktrees")
        .join(format!("helper-{run_id}-a{attempt}"));
    let path_arg = path
        .to_str()
        .ok_or("the worktree folder is not valid UTF-8")?;
    git(
        &env,
        repo,
        &["worktree", "add", "-b", &branch, path_arg, &base_sha],
    )?;

    // Git has just written the folder's `.git` file; the worker has not run yet.
    let dir = git(&env, &path, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = PathBuf::from(String::from_utf8_lossy(&dir.stdout).trim())
        .canonicalize()
        .map_err(|e| format!("the worktree's git directory is missing: {e}"))?;
    if git_dir.parent().and_then(Path::file_name) != Some(std::ffi::OsStr::new("worktrees")) {
        return Err("the worktree's git directory is not under .git/worktrees".to_string());
    }
    Ok(Worktree {
        path,
        branch,
        git_dir,
        base_sha,
    })
}

/// Removes the worktree folder (whatever the worker left in it), its entry in the repo's
/// `.git/worktrees`, and then its branch.
///
/// It refuses unless `path` is, once resolved, a folder named `helper-*` directly inside
/// `<repo>/.claude/worktrees` (and not a link), `branch` starts with `helper/`, and git lists
/// `path` as checked out on `branch`. Git runs in `repo`, never in the folder. A worker may have
/// rewritten the folder's `.git` file, and git then refuses to remove it even with `--force`; and
/// the folder may be gone already. In both cases the folder is deleted directly, and only the
/// entry of this worktree (the one whose `gitdir` file names `<path>/.git`) is deleted from
/// `.git/worktrees`: `git worktree prune` would also drop the entries of other worktrees.
pub fn discard(env: &Env, repo: &Path, path: &Path, branch: &str) -> Result<(), String> {
    if !branch.starts_with("helper/") {
        return Err("refused: only a helper/ branch is deleted".to_string());
    }
    let repo = repo
        .canonicalize()
        .map_err(|e| format!("the repo folder is missing: {e}"))?;
    let base = repo
        .join(".claude")
        .join("worktrees")
        .canonicalize()
        .map_err(|e| format!("the worktrees folder is missing: {e}"))?;
    let path = resolve(path).ok_or("the worktree folder has no existing parent")?;
    let named = path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("helper-"));
    if !named || path.parent() != Some(base.as_path()) {
        return Err("refused: not a helper worktree folder of this repo".to_string());
    }
    let present = match path.symlink_metadata() {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err("refused: the worktree folder is a link".to_string());
        }
        Ok(_) => true,
        Err(_) => false,
    };
    let env = git_env(env);
    let list = git(&env, &repo, &["worktree", "list", "--porcelain"])?;
    if !lists_branch(&String::from_utf8_lossy(&list.stdout), &path, branch) {
        return Err("refused: git does not list that folder on that branch".to_string());
    }

    let path_arg = path
        .to_str()
        .ok_or("the worktree folder is not valid UTF-8")?;
    let removed = present && git(&env, &repo, &["worktree", "remove", "--force", path_arg]).is_ok();
    if !removed {
        if present {
            std::fs::remove_dir_all(&path)
                .map_err(|e| format!("could not remove the worktree folder: {e}"))?;
        }
        remove_entry(&env, &repo, &path)?;
    }
    git(&env, &repo, &["branch", "-D", branch])?;
    Ok(())
}

/// `path` with its parent folder resolved (links and `..` followed) and its own name kept as it
/// is, so a link named like a helper folder stays a link. `None` when the parent is missing.
fn resolve(path: &Path) -> Option<PathBuf> {
    Some(path.parent()?.canonicalize().ok()?.join(path.file_name()?))
}

/// Deletes the entry of the worktree at `path` from `<common git dir>/worktrees`: the one folder
/// there whose `gitdir` file names `<path>/.git`. No such entry is not an error.
fn remove_entry(env: &Env, repo: &Path, path: &Path) -> Result<(), String> {
    let common = git(
        env,
        repo,
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
    )?;
    let common = PathBuf::from(String::from_utf8_lossy(&common.stdout).trim());
    let Ok(entries) = std::fs::read_dir(common.join("worktrees")) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("gitdir")) else {
            continue;
        };
        let names_path = Path::new(text.trim_end_matches('\n'))
            .parent()
            .is_some_and(|dir| dir == path || resolve(dir).as_deref() == Some(path));
        if names_path {
            return std::fs::remove_dir_all(entry.path())
                .map_err(|e| format!("could not remove the worktree's git entry: {e}"));
        }
    }
    Ok(())
}

/// True when the `git worktree list --porcelain` output has an entry for `path` on `branch`.
fn lists_branch(porcelain: &str, path: &Path, branch: &str) -> bool {
    let wanted = format!("refs/heads/{branch}");
    porcelain.split("\n\n").any(|entry| {
        let mut listed = None;
        let mut on = None;
        for line in entry.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                listed = resolve(Path::new(p));
            } else if let Some(b) = line.strip_prefix("branch ") {
                on = Some(b);
            }
        }
        listed.as_deref() == Some(path) && on == Some(wanted.as_str())
    })
}

/// Runs `git <args>` in `cwd` with the helper's safe options: its output, or the reason it failed.
fn git(env: &Env, cwd: &Path, args: &[&str]) -> Result<GitOut, String> {
    let all: Vec<&str> = SAFE_CONFIG.iter().chain(args).copied().collect();
    let Some(done) = (TimedGit { timeout: GIT_TIME }).run(env, cwd, &all) else {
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
