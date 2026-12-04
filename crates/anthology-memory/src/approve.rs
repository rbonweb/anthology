//! Repo approval (MS1): a port of `memory_sync`'s `_load_approved`, `is_approved`, `approve`,
//! `unapprove` and `ensure_union_attrs` (plan §3.6).
//!
//! Approvals live in `<anthology home>/approved-repos.json`: `{"repos": {<key>: {"approved":
//! "YYYY-MM-DD"}}, "version": 1}`, written as `json.dumps(indent=2, sort_keys=True) + "\n"`
//! through `_atomic_write`. An unreadable or invalid file means nothing is approved; the next
//! approval rewrites it.
//!
//! Errors are Python's: an `OSError` as `PyExc::OSError`, and a refusal to write through a
//! symlinked or special `.gitattributes` as `PyExc::Other("UnsafeTarget", <message>)`
//! (`anthology_core::fsx`).
//!
//! Beyond the port, this module keeps two things in git's own folder, never in the tree: the union
//! rule of the memory indexes in `info/attributes`, and, for a repo that is not approved, the
//! exclusion of the agent notes in `info/exclude`.

use std::path::{Path, PathBuf};

use anthology_core::git::Git;
use anthology_core::{Env, clock, fsx};
use anthology_pycompat::json::{self, Map, Value};
use anthology_pycompat::pyerr::PyExc;
use anthology_pycompat::str::split_ws;

use crate::repo::{anthology_home, git_out, repo_key};

/// `memory_sync.UNION_LINES`: the `merge=union` attributes of the generated indexes.
pub const UNION_LINES: [&str; 2] = [
    ".claude/memory/MEMORY.md merge=union",
    ".claude/agent-memory/*/MEMORY.md merge=union",
];

/// The rule older versions of `save` and `reindex` kept in `<note folder>/.gitattributes`, beside
/// the index they wrote. It sat in the tree as an untracked file in every worktree and agents kept
/// deleting it, so [`settle_union_rule`] now keeps [`UNION_LINES`] in the repo's `info/attributes`
/// instead and removes this line wherever it finds it.
pub const FOLDER_UNION_LINE: &str = "MEMORY.md merge=union";

/// The comment above [`AGENT_EXCLUDE_LINE`] in `info/exclude`, so that approving the repo removes
/// only what Anthology wrote and never a line the user added.
pub const AGENT_EXCLUDE_NOTE: &str =
    "# anthology: agent notes stay out of git until /anthology:setup approves this repo";

/// What [`exclude_agent_memory`] adds to `info/exclude`.
pub const AGENT_EXCLUDE_LINE: &str = "/.claude/agent-memory/";

/// `_approved_path(env)`.
pub fn approved_path(env: &Env) -> PathBuf {
    anthology_home(env).join("approved-repos.json")
}

/// `memory_sync._load_approved(env)`: `{"version": 1, "repos": {...}}`, with `repos` empty
/// when the file is missing, unreadable, not UTF-8, not JSON, or not an object holding an
/// object under `repos`.
pub fn load_approved(env: &Env) -> Map {
    let repos = std::fs::read(approved_path(env))
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|text| json::loads(&text).ok())
        .and_then(Value::into_object)
        .and_then(|mut data| data.remove("repos"))
        .and_then(Value::into_object)
        .unwrap_or_default();
    let mut out = Map::new();
    out.insert("version".into(), Value::Int(json::Int::Small(1)));
    out.insert("repos".into(), Value::Object(repos));
    out
}

/// `memory_sync.is_approved(key, env)`.
pub fn is_approved(key: &str, env: &Env) -> bool {
    repos(&load_approved(env)).contains_key(key)
}

/// `memory_sync.approve(root, env)`: records the repo at `root` as approved (today's date,
/// once), then adds the union merge attributes. Returns its key.
///
/// The approval is saved first: when `.gitattributes` is a symlink or not a regular file, the
/// `UnsafeTarget` error comes after the approval is already recorded, and nothing is written
/// through the link.
pub fn approve(root: &Path, env: &Env, git: &dyn Git) -> Result<String, PyExc> {
    let key = repo_key(root, env, git);
    let mut data = load_approved(env);
    if !repos(&data).contains_key(&key) {
        let mut entry = Map::new();
        entry.insert("approved".into(), Value::Str(clock::today_local().iso()));
        repos_mut(&mut data).insert(key.clone(), Value::Object(entry));
        save_approved(&data, env)?;
    }
    // Best effort, and before the `.gitattributes` write below can fail: an approved repo commits
    // its agent notes again; a refusal never fails setup.
    let _ = lift_agent_memory_exclude(root, env, git);
    ensure_union_attrs(root)?;
    Ok(key)
}

/// `memory_sync.unapprove(key, env)`: `false` when `key` was not approved.
pub fn unapprove(key: &str, env: &Env) -> Result<bool, PyExc> {
    let mut data = load_approved(env);
    if repos_mut(&mut data).remove(key).is_none() {
        return Ok(false);
    }
    save_approved(&data, env)?;
    Ok(true)
}

/// `memory_sync.ensure_union_attrs(root)`: adds each missing [`UNION_LINES`] line to
/// `<root>/.gitattributes` (lines compare with their whitespace collapsed); returns whether
/// it changed anything. Refuses a symlinked or special `.gitattributes` (`UnsafeTarget`).
pub fn ensure_union_attrs(root: &Path) -> Result<bool, PyExc> {
    let plan = plan_union_attrs(root)?;
    for line in &plan.missing {
        fsx::append_line(&plan.path, line)?;
    }
    Ok(!plan.missing.is_empty())
}

/// `git rev-parse --git-path <rel>` in `root`, made absolute. The paths of `info/` live in the
/// common git folder, so a linked worktree gets the main clone's file. `None` when git cannot say.
fn git_path(root: &Path, env: &Env, git: &dyn Git, rel: &str) -> Option<PathBuf> {
    let out = git_out(git, env, root, &["rev-parse", "--git-path", rel])?;
    let path = PathBuf::from(out);
    Some(if path.is_absolute() {
        path
    } else {
        root.join(path)
    })
}

/// Appends each [`UNION_LINES`] line that `path` lacks; returns whether it added any. Refuses a
/// symlinked or special file (`UnsafeTarget`) and never writes through it.
fn append_union_lines(path: &Path) -> Result<bool, PyExc> {
    let existing = fsx::read_regular(path, None)?;
    let missing = missing_union_lines(&String::from_utf8_lossy(&existing));
    for line in &missing {
        fsx::append_line(path, line)?;
    }
    Ok(!missing.is_empty())
}

/// Keeps the union rule for the memory indexes in the repo's `info/attributes` (both
/// [`UNION_LINES`], added once; the rest of the file stays). That file is in the common git
/// folder, so every linked worktree of the clone reads it, it is never committed, and no file
/// appears in the tree. Returns whether it changed anything; `false` as well when git cannot say
/// where the folder is. Refuses a symlinked or special file (`UnsafeTarget`).
pub fn ensure_info_union_attrs(root: &Path, env: &Env, git: &dyn Git) -> Result<bool, PyExc> {
    match git_path(root, env, git, "info/attributes") {
        Some(path) => append_union_lines(&path),
        None => Ok(false),
    }
}

/// Whether the repo's `info/attributes` holds both [`UNION_LINES`] (lines compare with their
/// whitespace collapsed). Reads only.
pub fn info_union_rule(root: &Path, env: &Env, git: &dyn Git) -> bool {
    git_path(root, env, git, "info/attributes")
        .and_then(|path| fsx::read_regular(&path, None).ok())
        .is_some_and(|bytes| missing_union_lines(&String::from_utf8_lossy(&bytes)).is_empty())
}

/// What `save` and `reindex` do about the union rule once they have written an index in `dir`:
/// put it in the repo's `info/attributes` ([`ensure_info_union_attrs`]) and, only when that is in
/// place, remove the [`FOLDER_UNION_LINE`] an older version kept in `<dir>/.gitattributes`
/// ([`remove_folder_union_attr`]). A file git tracks is left alone (a removal would show up as a
/// change in the user's tree), and so is one whose state git cannot tell. Best effort: the rule
/// only spares a merge conflict, so a refusal never fails the save.
pub fn settle_union_rule(root: &Path, dir: &Path, env: &Env, git: &dyn Git) {
    if ensure_info_union_attrs(root, env, git).is_ok()
        && info_union_rule(root, env, git)
        && untracked(root, &dir.join(".gitattributes"), env, git)
    {
        let _ = remove_folder_union_attr(dir);
    }
}

/// Is `path` (below `root`) known to git as not tracked? `git ls-files --error-unmatch` exits 1
/// for an untracked path; any other answer, or no answer, counts as "do not touch".
fn untracked(root: &Path, path: &Path, env: &Env, git: &dyn Git) -> bool {
    let Some(rel) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
        return false;
    };
    git.run(env, root, &["ls-files", "--error-unmatch", "--", rel])
        .is_some_and(|o| o.code == 1)
}

/// The text of one line of a file, for comparing: whitespace collapsed, bytes that are not UTF-8
/// replaced. Used to read only; a file is never written from this text.
fn line_text(line: &[u8]) -> String {
    split_ws(&String::from_utf8_lossy(line)).join(" ")
}

/// Removes the [`FOLDER_UNION_LINE`] line (whitespace collapsed) from `<dir>/.gitattributes`,
/// keeping every other line byte for byte, and the file itself when nothing else is left; returns
/// whether it changed anything. Refuses a symlinked or special file (`UnsafeTarget`) and never
/// writes through it.
pub fn remove_folder_union_attr(dir: &Path) -> Result<bool, PyExc> {
    let path = dir.join(".gitattributes");
    let existing = fsx::read_regular(&path, None)?;
    let kept: Vec<u8> = existing
        .split_inclusive(|b| *b == b'\n')
        .filter(|l| line_text(l) != FOLDER_UNION_LINE)
        .flatten()
        .copied()
        .collect();
    if kept.len() == existing.len() {
        return Ok(false);
    }
    if line_text(&kept).is_empty() {
        std::fs::remove_file(&path).map_err(PyExc::from)?;
    } else {
        fsx::atomic_write(&path, &kept, 0o644, ".tmp-", ".part")?;
    }
    Ok(true)
}

/// Keeps the repo's agent notes out of every commit: adds [`AGENT_EXCLUDE_NOTE`] and
/// [`AGENT_EXCLUDE_LINE`] to the repo's `info/exclude` (common to all linked worktrees) unless
/// that already has the pattern. Used where the repo is not approved in `/anthology:setup`, so
/// notes cannot ship in a public package. Returns whether it changed anything; `false` as well
/// when git cannot say where the folder is. Refuses a symlinked or special file (`UnsafeTarget`).
pub fn exclude_agent_memory(root: &Path, env: &Env, git: &dyn Git) -> Result<bool, PyExc> {
    let Some(path) = git_path(root, env, git, "info/exclude") else {
        return Ok(false);
    };
    let text = String::from_utf8_lossy(&fsx::read_regular(&path, None)?).into_owned();
    if has_line(&text, AGENT_EXCLUDE_LINE) {
        return Ok(false);
    }
    fsx::append_line(&path, AGENT_EXCLUDE_NOTE)?;
    fsx::append_line(&path, AGENT_EXCLUDE_LINE)?;
    Ok(true)
}

/// Whether the repo's `info/exclude` verifiably has [`AGENT_EXCLUDE_LINE`] (a line the user wrote
/// counts). Reads only; `false` when git cannot say where the file is or it cannot be read.
pub fn agent_memory_excluded(root: &Path, env: &Env, git: &dyn Git) -> bool {
    git_path(root, env, git, "info/exclude")
        .and_then(|path| fsx::read_regular(&path, None).ok())
        .is_some_and(|bytes| has_line(&String::from_utf8_lossy(&bytes), AGENT_EXCLUDE_LINE))
}

/// [`exclude_agent_memory`], then a second look: `true` only when the line is verifiably in the
/// file afterwards. A write that failed, or git that could not resolve the path, gives `false`,
/// so nothing may claim the notes are kept out of git.
pub fn ensure_agent_memory_excluded(root: &Path, env: &Env, git: &dyn Git) -> bool {
    exclude_agent_memory(root, env, git).is_ok() && agent_memory_excluded(root, env, git)
}

/// Undoes [`exclude_agent_memory`] once the repo is approved: removes each
/// [`AGENT_EXCLUDE_NOTE`] line together with the [`AGENT_EXCLUDE_LINE`] line right below it, and
/// nothing else, so a line the user wrote themselves stays, even a copy of the pattern. Other
/// lines are kept byte for byte. Returns whether it changed anything.
pub fn lift_agent_memory_exclude(root: &Path, env: &Env, git: &dyn Git) -> Result<bool, PyExc> {
    let Some(path) = git_path(root, env, git, "info/exclude") else {
        return Ok(false);
    };
    let bytes = fsx::read_regular(&path, None)?;
    let lines: Vec<&[u8]> = bytes.split_inclusive(|b| *b == b'\n').collect();
    let mut kept: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut changed = false;
    let mut i = 0;
    while i < lines.len() {
        let pair = i + 1 < lines.len()
            && line_text(lines[i]) == AGENT_EXCLUDE_NOTE
            && line_text(lines[i + 1]) == AGENT_EXCLUDE_LINE;
        if pair {
            changed = true;
            i += 2;
        } else {
            kept.extend_from_slice(lines[i]);
            i += 1;
        }
    }
    if changed {
        fsx::atomic_write(&path, &kept, 0o644, ".tmp-", ".part")?;
    }
    Ok(changed)
}

/// Does `text` have `line` as one of its lines (whitespace collapsed)?
fn has_line(text: &str, line: &str) -> bool {
    splitlines(text)
        .into_iter()
        .any(|l| split_ws(l).join(" ") == line)
}

/// What [`ensure_union_attrs`] would do to `<root>/.gitattributes`; see [`plan_union_attrs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnionAttrsPlan {
    /// `<root>/.gitattributes`.
    pub path: PathBuf,
    /// The file as it is now (lossy UTF-8); empty when it does not exist.
    pub existing: String,
    /// The [`UNION_LINES`] the file lacks, in order.
    pub missing: Vec<&'static str>,
}

impl UnionAttrsPlan {
    /// The file once [`ensure_union_attrs`] has run: `existing` kept as it is (a newline is added
    /// after its last line when that has none), then each missing line.
    pub fn updated(&self) -> String {
        let mut out = self.existing.clone();
        for line in &self.missing {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// Reads `<root>/.gitattributes` and returns which [`UNION_LINES`] it lacks (lines compare with
/// their whitespace collapsed), without writing anything. Refuses a symlinked or special file
/// (`UnsafeTarget`), as [`ensure_union_attrs`] does.
pub fn plan_union_attrs(root: &Path) -> Result<UnionAttrsPlan, PyExc> {
    let path = root.join(".gitattributes");
    let existing = fsx::read_regular(&path, None)?;
    let existing = String::from_utf8_lossy(&existing).into_owned();
    let missing = missing_union_lines(&existing);
    Ok(UnionAttrsPlan {
        path,
        existing,
        missing,
    })
}

/// The [`UNION_LINES`] that `text` lacks (lines compare with their whitespace collapsed).
fn missing_union_lines(text: &str) -> Vec<&'static str> {
    let have: Vec<String> = splitlines(text)
        .into_iter()
        .map(|l| split_ws(l).join(" "))
        .collect();
    UNION_LINES
        .into_iter()
        .filter(|line| !have.iter().any(|h| h == line))
        .collect()
}

/// Whether the commit `HEAD` of the repo at `root` has a union rule for its memory indexes: both
/// [`UNION_LINES`] in its `.gitattributes`, or else, for every index HEAD tracks, the root line
/// that covers it or a `.gitattributes` beside it (the folder rule older versions of `save`
/// wrote). A worktree or clone made from HEAD only has the rule then. With no tracked index, only
/// the root lines count. The repo's `info/attributes` is not looked at ([`info_union_rule`]).
/// `None` when that cannot be told (git missing or timed out, or no commit yet). Reads only.
pub fn union_rule_in_head(root: &Path, env: &Env, git: &dyn Git) -> Option<bool> {
    if git
        .run(env, root, &["rev-parse", "--verify", "-q", "HEAD"])?
        .code
        != 0
    {
        return None;
    }
    let shown = git.run(env, root, &["show", "HEAD:.gitattributes"])?;
    let missing = if shown.code == 0 {
        missing_union_lines(&String::from_utf8_lossy(&shown.stdout))
    } else {
        UNION_LINES.to_vec()
    };
    if missing.is_empty() {
        return Some(true);
    }
    let args = [
        "ls-tree",
        "-r",
        "--name-only",
        "HEAD",
        "--",
        ".claude/memory",
        ".claude/agent-memory",
    ];
    let listed = match git.run(env, root, &args) {
        Some(out) if out.code == 0 => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => return Some(false),
    };
    let files: Vec<&str> = listed.lines().collect();
    let indexes: Vec<(&str, &str)> = files.iter().filter_map(|f| index_dir_and_rule(f)).collect();
    if indexes.is_empty() {
        return Some(false);
    }
    Some(indexes.iter().all(|(dir, rule)| {
        !missing.contains(rule) || files.contains(&format!("{dir}/.gitattributes").as_str())
    }))
}

/// For a tracked memory index, its folder and the [`UNION_LINES`] line that covers it.
fn index_dir_and_rule(path: &str) -> Option<(&str, &'static str)> {
    let dir = path.strip_suffix("/MEMORY.md")?;
    if dir == ".claude/memory" {
        return Some((dir, UNION_LINES[0]));
    }
    let agent = dir.strip_prefix(".claude/agent-memory/")?;
    (!agent.is_empty() && !agent.contains('/')).then_some((dir, UNION_LINES[1]))
}

fn save_approved(data: &Map, env: &Env) -> Result<(), PyExc> {
    let mut text = json::dumps(&Value::Object(data.clone()), &json::INDENT2_SORTED);
    text.push('\n');
    fsx::atomic_write(
        &approved_path(env),
        text.as_bytes(),
        0o644,
        ".tmp-",
        ".part",
    )
}

fn repos(data: &Map) -> &Map {
    data.get("repos")
        .and_then(Value::as_object)
        .expect("load_approved always holds repos")
}

fn repos_mut(data: &mut Map) -> &mut Map {
    data.get_mut("repos")
        .and_then(Value::as_object_mut)
        .expect("load_approved always holds repos")
}

/// `str.splitlines()`: lines split at `\n`, `\r\n`, `\r`, `\v`, `\f`, `\x1c`–`\x1e`, U+0085,
/// U+2028 and U+2029, without the breaks; no trailing empty line.
pub(crate) fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(
            c,
            '\n' | '\r'
                | '\x0b'
                | '\x0c'
                | '\x1c'
                | '\x1d'
                | '\x1e'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if !brk {
            continue;
        }
        out.push(&s[start..i]);
        let mut next = i + c.len_utf8();
        if c == '\r' && it.peek().is_some_and(|&(_, n)| n == '\n') {
            it.next();
            next += 1;
        }
        start = next;
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("a\nb"), ["a", "b"]);
        assert_eq!(splitlines("a\r\nb\n"), ["a", "b"]);
        assert_eq!(splitlines("a\r\rb\u{2028}c\x0bd"), ["a", "", "b", "c", "d"]);
        assert_eq!(splitlines("\n"), [""]);
    }
}
