//! The commit of a helper job.
//!
//! The worker never commits and has no git. The command stages the checked paths and commits them
//! itself, with the user's own git identity. A commit made by a subprocess of the binary never
//! passes through the Bash hooks that guard Claude Code's commits, so the same checks run here, in
//! process, on the staged diff and on the message: attribution, the owner's own details (home path,
//! git email, host name, banned names) and secrets. The message is built from the spec's title,
//! never from model text.
//!
//! Three rules keep the worker's files from acting on the host:
//!
//! - **No hooks.** Every git call here runs with `core.hooksPath=/dev/null`, and the commit with
//!   `--no-verify`. A hook, or pre-commit tooling that a hook starts, would run worker-written code
//!   on the host with network access, which the test container exists to prevent. Signing stays as
//!   the user configured it.
//! - **The folder's `.git` file is never read.** The worker can rewrite it (the test container
//!   mounts the folder). Every git call names the worktree's own git directory, outside the folder,
//!   with `--git-dir` and `--work-tree`, and runs with a minimal environment.
//! - **Only what was checked is committed.** The index holds nothing outside the allowed paths, no
//!   symlink and no submodule entry; the tree that was written before the scan is the tree of the
//!   new commit, and its parent is the commit the branch was cut from.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::fmt;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anthology_core::Env;
use anthology_core::git::{Git, GitOut, TimedGit};
use anthology_memory::commit_scan::{
    added_secret_labels, attribution_found, block_message, context_for, first_line, scan_diff,
    scan_message,
};

use crate::worktree::{SAFE_CONFIG, git_env, git_message, valid_sha};

/// The longest commit title, in characters.
const TITLE_CHARS: usize = 72;

/// Time for one git call: a staged diff of a large job takes longer than a status.
const GIT_TIME: Duration = Duration::from_secs(60);

/// A commit title: one line of 1 to 72 characters, with no control character. Only
/// [`commit_title`] makes one, so [`commit`] never sees another kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title(String);

impl Title {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The commit title of a spec: the first line that starts `# ` (without those two characters),
/// else the first line that holds text, trimmed, with each control character (a tab, say) written
/// as a space, and cut to 72 characters. `None` when the spec holds no text.
pub fn commit_title(spec_text: &str) -> Option<Title> {
    let line = spec_text
        .lines()
        .find_map(|l| l.strip_prefix("# ").filter(|rest| !rest.trim().is_empty()))
        .or_else(|| spec_text.lines().find(|l| !l.trim().is_empty()))?;
    let title: String = line
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(TITLE_CHARS)
        .collect();
    let title = title.trim_end();
    (!title.is_empty()).then(|| Title(title.to_string()))
}

/// Why a commit was not made. Nothing is left staged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitRefusal {
    /// The title carries an assistant attribution.
    Attribution,
    /// The diff or the title holds the owner's own details. The text names kinds and places, never
    /// the matched values.
    Privacy(String),
    /// The diff adds a secret: the labels of what matched, never the values.
    Secret(Vec<&'static str>),
    /// Git failed or did not finish, or a check of the index, the branch or the commit failed.
    Git(String),
}

impl fmt::Display for CommitRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommitRefusal::Attribution => f.write_str("the commit title carries an attribution"),
            CommitRefusal::Privacy(message) => f.write_str(message),
            CommitRefusal::Secret(labels) => {
                write!(f, "the diff adds a secret ({})", labels.join(", "))
            }
            CommitRefusal::Git(message) => f.write_str(message),
        }
    }
}

/// A commit that was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committed {
    /// The new commit's sha. `None` when git could not be asked for it afterwards.
    pub sha: Option<String>,
    /// Set when the commit was made but could not be checked afterwards (git failed to answer).
    pub note: Option<String>,
}

/// Stages `paths` in `folder` and commits them with `title`.
///
/// - `git_dir` is the worktree's own git directory ([`crate::worktree::Worktree::git_dir`]); the
///   folder's `.git` file is not read.
/// - `expected_head` is the sha the branch was cut from ([`crate::worktree::Worktree::base_sha`]).
///   The commit must be made on it and be its direct child.
/// - `env` must come from the user's own process (`Env::from_process` in `anthology-cli`), never
///   from the worker or from anything the worker wrote. It must have `HOME` set: the privacy scan
///   needs the owner's home, and without it the scan would check nothing. Git itself gets only a
///   short list of its variables ([`crate::worktree::git_env`]); the identity variables in that
///   list, `GIT_AUTHOR_EMAIL` and `GIT_COMMITTER_EMAIL`, are scanned for like the configured email.
///
/// In order: the checks of the git directory, the branch and `HEAD`; the check that no submodule
/// entry (a gitlink) lies under `paths`; `git add`; the checks of what is staged; the staged diff
/// through the privacy scan; the added lines through the secret scan; the title through the
/// attribution rule and the privacy scan; then `git commit`, and a check that the commit holds the
/// tree that was scanned. On any refusal after `git add` the index is reset (and, if the commit
/// was made, the branch is moved back to `expected_head`), so nothing stays staged.
pub fn commit(
    env: &Env,
    folder: &Path,
    git_dir: &Path,
    expected_head: &str,
    paths: &[String],
    title: &Title,
) -> Result<Committed, CommitRefusal> {
    if env.get("HOME").is_none_or(str::is_empty) {
        return Err(refused("HOME is not set, so the privacy scan cannot run"));
    }
    if !valid_sha(expected_head) {
        return Err(refused("the expected HEAD is not a full sha"));
    }
    let folder = folder
        .canonicalize()
        .map_err(|e| refused(&format!("the job folder is missing: {e}")))?;
    let git_dir = git_dir
        .canonicalize()
        .map_err(|e| refused(&format!("the worktree's git directory is missing: {e}")))?;
    // The git directory is a worktree's, `<repo>/.git/worktrees/<name>`, and not in the folder the
    // worker can write.
    if git_dir.starts_with(&folder) {
        return Err(refused("the git directory is inside the job folder"));
    }
    if git_dir.parent().and_then(Path::file_name) != Some(OsStr::new("worktrees")) {
        return Err(refused("the git directory is not a .git/worktrees entry"));
    }
    let git = GitRun::new(env, &folder, &git_dir);
    let mut progress = Progress::Untouched;
    checked_commit(
        env,
        &git,
        &git_dir,
        expected_head,
        paths,
        title,
        &mut progress,
    )
    .map_err(|refusal| undo(&git, expected_head, progress, refusal))
}

fn refused(why: &str) -> CommitRefusal {
    CommitRefusal::Git(format!("refused: {why}"))
}

/// How far a commit got, so a refusal undoes only what was done.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Progress {
    /// Nothing of ours is in the index yet.
    Untouched,
    /// `git add` ran (or was about to).
    Staging,
    /// `git commit` made the commit.
    Committed,
}

/// Puts the index back, and the branch too when the commit was made; does nothing before `git add`
/// ran. A reset that fails is part of the refusal: the caller must know something may be staged.
fn undo(
    git: &GitRun,
    expected_head: &str,
    progress: Progress,
    refusal: CommitRefusal,
) -> CommitRefusal {
    let reset: Vec<&str> = match progress {
        Progress::Untouched => return refusal,
        Progress::Staging => vec!["reset", "-q"],
        Progress::Committed => vec!["reset", "-q", expected_head, "--"],
    };
    match git.run(&reset) {
        Ok(_) => refusal,
        Err(e) => CommitRefusal::Git(format!("{refusal}; and {e}")),
    }
}

fn checked_commit(
    env: &Env,
    git: &GitRun,
    git_dir: &Path,
    expected_head: &str,
    paths: &[String],
    title: &Title,
    progress: &mut Progress,
) -> Result<Committed, CommitRefusal> {
    // Git reads the directory we named, and the branch is a helper's, cut from the commit we expect.
    let named = git.run(&["rev-parse", "--absolute-git-dir"])?;
    let named = PathBuf::from(OsStr::from_bytes(first_line(&named.stdout)));
    if named.canonicalize().ok().as_deref() != Some(git_dir) {
        return Err(refused("git does not read the worktree's git directory"));
    }
    let branch = git.run(&["symbolic-ref", "-q", "--short", "HEAD"])?;
    if !branch.stdout.starts_with(b"helper/") {
        return Err(refused("the checked-out branch is not a helper branch"));
    }
    let head = git.run(&["rev-parse", "HEAD"])?;
    if first_line(&head.stdout) != expected_head.as_bytes() {
        return Err(refused("HEAD is not the commit the branch was cut from"));
    }

    if paths.is_empty() {
        return Err(refused("no paths to commit"));
    }
    // `git add` over a submodule entry runs a status inside the folder of that submodule, and the
    // worker can fill that folder with a repo whose config names a filter program. So no gitlink
    // may lie under `paths`, and this check comes before `git add`.
    let mut listed = vec!["--literal-pathspecs", "ls-files", "-s", "-z", "--"];
    listed.extend(paths.iter().map(String::as_str));
    let indexed = git.run(&listed)?;
    if let Some(entry) = indexed
        .stdout
        .split(|&b| b == 0)
        .find(|e| e.starts_with(b"160000 "))
    {
        let name = entry.split(|&b| b == b'\t').nth(1).unwrap_or_default();
        return Err(refused(&format!(
            "{} is a submodule entry in the index",
            show(name)
        )));
    }

    // A path is a literal name: a glob in a file name must not stage its neighbors.
    *progress = Progress::Staging;
    let mut add = vec!["--literal-pathspecs", "add", "--"];
    add.extend(paths.iter().map(String::as_str));
    git.run(&add)?;
    check_staged(git, paths)?;

    // The tree that is scanned is the tree that is committed.
    let tree = git.run(&["write-tree"])?;
    let tree = String::from_utf8_lossy(first_line(&tree.stdout)).into_owned();

    // `--text`: a file git takes for binary (a NUL in its first 8 KiB) is still scanned.
    let staged = git.run(&[
        "diff",
        "--cached",
        "--text",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "-U0",
        "--inter-hunk-context=0",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--submodule=short",
        "-M",
    ])?;
    // The whole diff is scanned, with no cap: what is committed is what was checked.
    let diff = String::from_utf8_lossy(&staged.stdout);

    // The privacy allow file is the owner's, in the main repo: never one the worker could write.
    let common = git.run(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let common = PathBuf::from(OsStr::from_bytes(first_line(&common.stdout)));
    let top = match common.parent() {
        Some(top) if common.is_absolute() && common.file_name() == Some(OsStr::new(".git")) => top,
        _ => return Err(refused("cannot find the main repo folder")),
    };
    let repo = top
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // An unset key (exit 1) is no email. Git that did not run, or failed otherwise, is a refusal.
    let broken: RefCell<Option<String>> = RefCell::new(None);
    let out = |args: &[&str]| -> Option<Vec<u8>> {
        match git.raw(args) {
            Some(done) if done.code == 0 => Some(done.stdout),
            Some(done) if done.code == 1 => None,
            Some(done) => {
                *broken.borrow_mut() = Some(format!("git failed: {}", git_message(&done)));
                None
            }
            None => {
                *broken.borrow_mut() = Some("git did not run or did not finish".to_string());
                None
            }
        }
    };
    let mut ctx = context_for(env, top, &repo, &out);
    if let Some(why) = broken.take() {
        return Err(refused(&why));
    }
    // The identity variables git is given are the owner's address too.
    for var in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
        if let Some(email) = env.get(var).map(str::trim).filter(|e| !e.is_empty())
            && !ctx.emails.iter().any(|e| e == email)
        {
            ctx.emails.push(email.to_string());
        }
    }

    let findings = scan_diff(&diff, &ctx);
    if !findings.is_empty() {
        return Err(CommitRefusal::Privacy(block_message(&findings)));
    }
    let secrets = added_secret_labels(&diff);
    if !secrets.is_empty() {
        return Err(CommitRefusal::Secret(secrets));
    }
    if attribution_found(title.as_str()) {
        return Err(CommitRefusal::Attribution);
    }
    let findings = scan_message(title.as_str(), &ctx);
    if !findings.is_empty() {
        return Err(CommitRefusal::Privacy(block_message(&findings)));
    }

    git.run(&["commit", "-q", "--no-verify", "-m", title.as_str()])?;
    *progress = Progress::Committed;

    // The commit must hold exactly the tree that was scanned, on top of the expected commit. If
    // git cannot be asked, the commit stands: it was made, and is reported as made.
    let unchecked = || Committed {
        sha: None,
        note: Some("the commit was made, but git could not be asked to check it".to_string()),
    };
    let Some(after) = git
        .raw(&["rev-parse", "HEAD", "HEAD^", "HEAD^{tree}"])
        .filter(|done| done.code == 0)
    else {
        return Ok(unchecked());
    };
    let text = String::from_utf8_lossy(&after.stdout);
    let [sha, parent, new_tree] = text.lines().collect::<Vec<_>>()[..] else {
        return Ok(unchecked());
    };
    if parent != expected_head || new_tree != tree {
        return Err(refused(
            "the commit is not the checked tree on the expected commit; it was undone",
        ));
    }
    Ok(Committed {
        sha: Some(sha.to_string()),
        note: None,
    })
}

/// The index holds only files under `paths`, and no symlink and no submodule entry.
fn check_staged(git: &GitRun, paths: &[String]) -> Result<(), CommitRefusal> {
    let raw = git.run(&["diff", "--cached", "--raw", "-z", "--no-renames"])?;
    let mut tokens = raw.stdout.split(|&b| b == 0).filter(|t| !t.is_empty());
    while let Some(meta) = tokens.next() {
        let Some(name) = tokens.next() else {
            return Err(refused("git printed a staged entry with no name"));
        };
        // `:<old mode> <new mode> <old sha> <new sha> <status>`
        let new_mode = meta.split(|&b| b == b' ').nth(1).unwrap_or_default();
        let shown = show(name);
        match new_mode {
            b"160000" => return Err(refused(&format!("{shown} is a submodule entry"))),
            b"120000" => return Err(refused(&format!("{shown} is a symlink"))),
            _ => {}
        }
        let inside = paths.iter().any(|p| {
            let p = p.trim_end_matches('/').as_bytes();
            name == p || (name.starts_with(p) && name.get(p.len()) == Some(&b'/'))
        });
        if !inside {
            return Err(refused(&format!("{shown} is staged but not in the paths")));
        }
    }
    Ok(())
}

/// A file name from the repo, as text that is safe to print: escaped, and cut short.
fn show(name: &[u8]) -> String {
    let text: String = String::from_utf8_lossy(name)
        .chars()
        .take(60)
        .flat_map(char::escape_debug)
        .collect();
    format!("\"{text}\"")
}

/// Git, run in the job folder on the worktree's own git directory.
struct GitRun<'a> {
    env: Env,
    folder: &'a Path,
    front: Vec<String>,
}

impl<'a> GitRun<'a> {
    fn new(env: &Env, folder: &'a Path, git_dir: &Path) -> GitRun<'a> {
        let mut front: Vec<String> = SAFE_CONFIG.iter().map(|s| s.to_string()).collect();
        front.push(format!("--git-dir={}", git_dir.display()));
        front.push(format!("--work-tree={}", folder.display()));
        GitRun {
            env: git_env(env),
            folder,
            front,
        }
    }

    /// `None` when git did not run or did not finish.
    fn raw(&self, args: &[&str]) -> Option<GitOut> {
        let all: Vec<&str> = self
            .front
            .iter()
            .map(String::as_str)
            .chain(args.iter().copied())
            .collect();
        (TimedGit { timeout: GIT_TIME }).run(&self.env, self.folder, &all)
    }

    /// The output of a git that ran and exited with 0.
    fn run(&self, args: &[&str]) -> Result<GitOut, CommitRefusal> {
        let name = args.iter().find(|a| !a.starts_with('-')).unwrap_or(&"");
        let Some(done) = self.raw(args) else {
            return Err(CommitRefusal::Git(format!(
                "git {name} did not run or did not finish"
            )));
        };
        if done.code != 0 {
            return Err(CommitRefusal::Git(format!(
                "git {name} failed: {}",
                git_message(&done)
            )));
        }
        Ok(done)
    }
}
