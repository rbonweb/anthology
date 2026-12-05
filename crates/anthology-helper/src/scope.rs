//! Scope and diff checks (helper engine, Task 11).
//!
//! A helper job is handed a scope: the repo-relative files and folders it may change. After the
//! job ends, [`changes`] reads what the working tree now differs in and [`check`] holds each
//! change against the scope. Paths in a change come from git and from the job, so they are
//! untrusted text: [`Violation`] prints them quoted, escaped and cut.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use anthology_core::Env;
use anthology_core::git::{Git, TimedGit};

use crate::worktree::{SAFE_CONFIG, git_env};

/// How much of a file is probed for a NUL byte.
const TEXT_PROBE: u64 = 8 * 1024;

/// Does `name`, with its letter case folded, equal `lower` (a lower-case name)? File systems on
/// macOS and Windows fold case, so `.GitHub` is `.github` there.
fn is_named(name: &str, lower: &str) -> bool {
    name.to_lowercase() == lower
}

/// Folder names (lower case) that are protected wherever they appear in a path.
const PROTECTED_DIRS: [&str; 10] = [
    ".git",
    ".claude",
    ".github",
    ".opencode",
    ".circleci",
    ".buildkite",
    ".husky",
    ".githooks",
    ".vscode",
    ".devcontainer",
];

/// File names (lower case) that are protected wherever they appear; `.env` and `.env.*` are
/// matched apart.
const PROTECTED_FILES: [&str; 10] = [
    ".gitlab-ci.yml",
    ".pre-commit-config.yaml",
    ".travis.yml",
    "azure-pipelines.yml",
    "jenkinsfile",
    ".mcp.json",
    ".envrc",
    ".gitmodules",
    ".gitattributes",
    "package.json",
];

/// Path components (lower case) that mark a test folder.
const TEST_DIRS: [&str; 6] = ["test", "tests", "__tests__", "spec", "specs", "testdata"];

/// A name in quotes, with control characters, quotes and backslashes escaped and a long one cut.
fn show(name: &str) -> String {
    const CUT: usize = 60;
    let mut out: String = name
        .chars()
        .take(CUT)
        .flat_map(char::escape_default)
        .collect();
    if name.chars().nth(CUT).is_some() {
        out.push_str("...");
    }
    format!("\"{out}\"")
}

/// The meaningful components of a repo-relative path.
fn components(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|c| !c.is_empty() && *c != ".")
}

/// The repo-relative files and folders a job may change, normalized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    entries: Vec<String>,
}

/// One scope entry in its normal form: no `./`, no doubled or trailing `/`.
fn normalize(item: &str) -> Result<String, String> {
    if item.contains('\0') {
        return Err(format!("scope entry {} holds a NUL byte", show(item)));
    }
    if item.starts_with('/') {
        return Err(format!("scope entry {} is absolute", show(item)));
    }
    let mut parts = Vec::new();
    for part in item.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(format!("scope entry {} climbs out with ..", show(item))),
            p if is_named(p, ".git") => {
                return Err(format!("scope entry {} reaches into .git", show(item)));
            }
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        return Err(format!("scope entry {} names nothing", show(item)));
    }
    Ok(parts.join("/"))
}

/// The scope for `items`. Refuses an empty list and any entry that is empty, absolute, holds
/// `..` or `.git`, or holds a NUL; strips `./` and a trailing `/`.
pub fn parse_scope(items: &[String]) -> Result<Scope, String> {
    if items.is_empty() {
        return Err("the scope is empty".to_string());
    }
    let entries = items
        .iter()
        .map(|item| normalize(item))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Scope { entries })
}

impl Scope {
    /// Is `path` an entry or under an entry that is a folder?
    pub fn contains(&self, path: &str) -> bool {
        self.entries.iter().any(|entry| {
            path.strip_prefix(entry.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
    }

    /// Is `path` itself an entry?
    pub fn names_exactly(&self, path: &str) -> bool {
        self.entries.iter().any(|entry| entry == path)
    }

    pub fn entries(&self) -> &[String] {
        &self.entries
    }
}

/// One path the working tree differs in from the last commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Repo-relative, as git prints it. A nested repository ends in `/`.
    pub path: String,
    pub untracked: bool,
    /// The path is a symlink on disk now (a type change to a link included).
    pub link: bool,
}

/// The changes in `folder`, from `git status` (staged, unstaged, deleted and untracked files; a
/// rename is a delete and an add), each marked when it is a link.
///
/// Git runs the way the commit step runs it: no hooks, a minimal environment, and the worktree's
/// own `git_dir` named on the command line, never the `.git` file the worker can rewrite.
/// `--ignore-submodules=all` keeps status out of every submodule folder: the worker can fill one
/// with a repository whose config names a filter or fsmonitor program, which git would run on the
/// host. A nested repository that is not in the index still shows (as one record).
pub fn changes(env: &Env, folder: &Path, git_dir: &Path) -> Result<Vec<Change>, String> {
    let mut args: Vec<String> = SAFE_CONFIG.iter().map(|s| (*s).to_string()).collect();
    args.push(format!("--git-dir={}", git_dir.display()));
    args.push(format!("--work-tree={}", folder.display()));
    args.extend(
        [
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
            "--ignore-submodules=all",
        ]
        .map(str::to_string),
    );
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = TimedGit::default()
        .run(&git_env(env), folder, &args)
        .ok_or("git status did not run: git is missing, cannot start or timed out")?;
    if out.code != 0 {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr.lines().next().unwrap_or("");
        return Err(format!("git status failed ({}): {}", out.code, show(line)));
    }
    let mut found = parse_porcelain(&out.stdout)?;
    mark_links(folder, &mut found);
    Ok(found)
}

/// The records of `status --porcelain=v1 -z`: `XY`, a space, the path, a NUL.
fn parse_porcelain(raw: &[u8]) -> Result<Vec<Change>, String> {
    let mut found = Vec::new();
    for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let (Some(status), Some(b' '), Some(path)) =
            (record.get(..2), record.get(2), record.get(3..))
        else {
            return Err("git status gave a record in an unknown shape".to_string());
        };
        let path = std::str::from_utf8(path)
            .map_err(|_| "git status gave a path that is not UTF-8".to_string())?;
        found.push(Change {
            path: path.to_string(),
            untracked: status == b"??",
            link: false,
        });
    }
    Ok(found)
}

/// Marks each change whose path is a symlink on disk now (a deleted path is none).
fn mark_links(folder: &Path, found: &mut [Change]) {
    for change in found {
        change.link = std::fs::symlink_metadata(folder.join(&change.path))
            .is_ok_and(|m| m.file_type().is_symlink());
    }
}

/// A change that breaks the rules of the job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// A tracked file outside the scope changed.
    Outside(String),
    /// A protected path changed, and the scope does not name it exactly.
    Protected(String),
    /// A test file changed in a job that does not write tests.
    TestEdited(String),
    /// A new file appeared outside the scope.
    Stray(String),
    /// The path is a symlink, whatever it points at: a link can reach a protected file or
    /// anything outside the scope.
    Link(String),
    /// The path is a folder git shows as one record because it holds its own repository; its
    /// files would never be committed with this one.
    Nested(String),
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::Outside(p) => write!(f, "changed a file outside the scope: {}", show(p)),
            Violation::Protected(p) => write!(
                f,
                "changed a protected path that the scope does not name exactly: {}",
                show(p)
            ),
            Violation::TestEdited(p) => {
                write!(
                    f,
                    "changed a test file in a job that writes no tests: {}",
                    show(p)
                )
            }
            Violation::Stray(p) => write!(f, "created a file outside the scope: {}", show(p)),
            Violation::Link(p) => {
                write!(f, "made a symbolic link, which a job may not: {}", show(p))
            }
            Violation::Nested(p) => write!(
                f,
                "made a nested git repository, which a job may not: {}",
                show(p)
            ),
        }
    }
}

/// Every change that breaks a rule, in the order given. Each change reports at most one
/// violation: protected first, then a link, then a nested repository, then outside the scope,
/// then a test edit. A link and a nested repository are refused whatever the scope names, and
/// writing tests does not widen the scope.
pub fn check(changes: &[Change], scope: &Scope, writes_tests: bool) -> Vec<Violation> {
    changes
        .iter()
        .filter_map(|change| violation(change, scope, writes_tests))
        .collect()
}

fn violation(change: &Change, scope: &Scope, writes_tests: bool) -> Option<Violation> {
    let path = change.path.as_str();
    let in_git = components(path).any(|c| is_named(c, ".git"));
    if in_git || (is_protected(path) && !scope.names_exactly(path)) {
        return Some(Violation::Protected(path.to_string()));
    }
    if change.link {
        return Some(Violation::Link(path.to_string()));
    }
    if path.ends_with('/') {
        return Some(Violation::Nested(path.to_string()));
    }
    if !scope.contains(path) {
        let path = path.to_string();
        return Some(if change.untracked {
            Violation::Stray(path)
        } else {
            Violation::Outside(path)
        });
    }
    (!writes_tests && is_test_path(path)).then(|| Violation::TestEdited(path.to_string()))
}

/// Does the path hold configuration that runs code or sets policy (CI, hooks, agent settings,
/// package scripts, secrets)? A scope passes such a path only by naming it exactly; a folder entry
/// never covers it, and `.git` never passes. Names match in any letter case, at any depth.
pub fn is_protected(path: &str) -> bool {
    let Some(last) = components(path).last() else {
        return false;
    };
    let in_folder = components(path).any(|c| PROTECTED_DIRS.iter().any(|d| is_named(c, d)));
    let env_name = {
        let lower = last.to_lowercase();
        lower == ".env" || lower.starts_with(".env.")
    };
    in_folder || env_name || PROTECTED_FILES.iter().any(|f| is_named(last, f))
}

/// Is this a test file or in a test folder? A component `test`, `tests`, `__tests__`, `spec`,
/// `specs` or `testdata`; or a file `test_*`, `*_test.*`, `*.test.*`, `*.spec.*`, `*_spec.*` or
/// `conftest.py`.
pub fn is_test_path(path: &str) -> bool {
    let in_folder = components(path).any(|c| TEST_DIRS.iter().any(|d| is_named(c, d)));
    let Some(last) = components(path).last() else {
        return false;
    };
    let name = last.to_lowercase();
    in_folder
        || name.starts_with("test_")
        || name.contains("_test.")
        || name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_spec.")
        || name == "conftest.py"
}

/// The bytes of the regular files under the scope that hold no NUL in their first 8 KiB: the text
/// a reviewer would read. Links are not followed and not counted, and an entry behind a linked
/// folder is skipped; an entry that does not exist counts for nothing. It stops once the total
/// passes `cap` and returns a value above `cap`; a total at or under `cap` is exact.
pub fn text_size(folder: &Path, scope: &Scope, cap: u64) -> Result<u64, String> {
    let mut total = 0;
    let mut seen = BTreeSet::new();
    for entry in scope.entries() {
        if behind_link(folder, entry) {
            continue;
        }
        walk(&folder.join(entry), cap, &mut total, &mut seen)?;
        if total > cap {
            break;
        }
    }
    Ok(total)
}

/// Is any part of `entry`, taken from `folder` down, a symlink? Reading through one would leave
/// the folder.
fn behind_link(folder: &Path, entry: &str) -> bool {
    let mut path = folder.to_path_buf();
    entry.split('/').any(|part| {
        path.push(part);
        std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink())
    })
}

fn walk(
    path: &Path,
    cap: u64,
    total: &mut u64,
    seen: &mut BTreeSet<PathBuf>,
) -> Result<(), String> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(read_error(path, &e)),
    };
    if meta.is_file() {
        if seen.insert(path.to_path_buf()) && holds_text(path)? {
            *total = total.saturating_add(meta.len());
        }
    } else if meta.is_dir() {
        let mut names = Vec::new();
        for item in std::fs::read_dir(path).map_err(|e| read_error(path, &e))? {
            names.push(item.map_err(|e| read_error(path, &e))?.file_name());
        }
        names.sort();
        for name in names {
            walk(&path.join(name), cap, total, seen)?;
            if *total > cap {
                break;
            }
        }
    }
    Ok(())
}

/// Does the file hold no NUL in its first 8 KiB? A file that vanished meanwhile counts as no.
fn holds_text(path: &Path) -> Result<bool, String> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(read_error(path, &e)),
    };
    let mut head = Vec::new();
    file.take(TEXT_PROBE)
        .read_to_end(&mut head)
        .map_err(|e| read_error(path, &e))?;
    Ok(!head.contains(&0))
}

fn read_error(path: &Path, e: &std::io::Error) -> String {
    format!(
        "cannot read {}: {}",
        show(&path.to_string_lossy()),
        e.kind()
    )
}
