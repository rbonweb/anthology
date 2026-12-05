//! The commit of a helper job.
//!
//! The worker never commits and has no git. The command stages the checked paths and commits them
//! itself, with the user's own git identity. A commit made by a subprocess of the binary never
//! passes through the Bash hooks that guard Claude Code's commits, so the same checks run here, in
//! process, on the staged diff and on the message: attribution, the owner's own details (home path,
//! git email, host name, banned names) and secrets. The message is built from the spec's title,
//! never from model text.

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

use crate::worktree::git_message;

/// The longest commit title, in characters.
const TITLE_CHARS: usize = 72;

/// Time for one git call: a staged diff of a large job takes longer than a status.
const GIT_TIME: Duration = Duration::from_secs(60);

/// The commit title of a spec: the first line that starts `# ` (without those two characters),
/// else the first line that holds text, trimmed and cut to 72 characters. `None` when the spec
/// holds no text.
pub fn commit_title(spec_text: &str) -> Option<String> {
    let line = spec_text
        .lines()
        .find_map(|l| l.strip_prefix("# ").filter(|rest| !rest.trim().is_empty()))
        .or_else(|| spec_text.lines().find(|l| !l.trim().is_empty()))?;
    let title: String = line.trim().chars().take(TITLE_CHARS).collect();
    Some(title.trim_end().to_string())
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
    /// Git failed, or did not finish.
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

/// Stages `paths` in `folder` and commits them with `title`. Returns the new commit's sha.
///
/// In order: `git add`, the staged diff through the privacy scan, the added lines through the
/// secret scan, the title through the attribution rule and the privacy scan, then `git commit`.
/// On any refusal, `git reset -q` runs first, so nothing stays staged.
pub fn commit(
    env: &Env,
    folder: &Path,
    paths: &[String],
    title: &str,
) -> Result<String, CommitRefusal> {
    let result = checked_commit(env, folder, paths, title);
    if result.is_err() {
        let _ = TimedGit { timeout: GIT_TIME }.run(env, folder, &["reset", "-q"]);
    }
    result
}

fn checked_commit(
    env: &Env,
    folder: &Path,
    paths: &[String],
    title: &str,
) -> Result<String, CommitRefusal> {
    if paths.is_empty() {
        return Err(CommitRefusal::Git("no paths to commit".to_string()));
    }
    let git = |args: &[&str]| -> Result<GitOut, CommitRefusal> {
        let name = args.iter().find(|a| !a.starts_with('-')).unwrap_or(&"");
        let Some(done) = (TimedGit { timeout: GIT_TIME }).run(env, folder, args) else {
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
    };

    // A path is a literal name: a glob in a file name must not stage its neighbors.
    let mut add = vec!["--literal-pathspecs", "add", "--"];
    add.extend(paths.iter().map(String::as_str));
    git(&add)?;

    let staged = git(&[
        "diff",
        "--cached",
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

    let out = |args: &[&str]| git(args).ok().map(|done| done.stdout);
    let repo = repo_name(&out, folder);
    let ctx = context_for(env, folder, &repo, &out);

    let findings = scan_diff(&diff, &ctx);
    if !findings.is_empty() {
        return Err(CommitRefusal::Privacy(block_message(&findings)));
    }
    let secrets = added_secret_labels(&diff);
    if !secrets.is_empty() {
        return Err(CommitRefusal::Secret(secrets));
    }
    if attribution_found(title) {
        return Err(CommitRefusal::Attribution);
    }
    let findings = scan_message(title, &ctx);
    if !findings.is_empty() {
        return Err(CommitRefusal::Privacy(block_message(&findings)));
    }

    git(&["commit", "-m", title])?;
    let head = git(&["rev-parse", "HEAD"])?;
    Ok(String::from_utf8_lossy(&head.stdout).trim().to_string())
}

/// The name of the repo: the folder that holds the shared `.git` (so a worktree has its main
/// repo's name), else the name of the top folder. The privacy hook names a repo the same way.
fn repo_name(out: &dyn Fn(&[&str]) -> Option<Vec<u8>>, top: &Path) -> String {
    if let Some(common) = out(&["rev-parse", "--path-format=absolute", "--git-common-dir"]) {
        let common = PathBuf::from(OsStr::from_bytes(first_line(&common)));
        if common.is_absolute()
            && common.file_name() == Some(OsStr::new(".git"))
            && let Some(name) = common.parent().and_then(Path::file_name)
        {
            return name.to_string_lossy().into_owned();
        }
    }
    top.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
