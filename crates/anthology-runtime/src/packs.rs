//! `anthology skills list|find|inspect|attach|detach`: skill packs are ordinary Claude Code
//! plugins, so this wraps the `claude plugin` CLI and reads pack folders as files only.
//!
//! - The `claude` binary is `$CLAUDE_BIN` if set, else `claude` ([`claude_bin`]). Arguments go to
//!   it as argv, never through a shell, and a pack or search word is checked first.
//! - Inspecting a pack ([`inspect_dir`]) reads the pack folder as data, never following a
//!   symlink and never running anything a pack ships. Anything the inspection cannot prove
//!   harmless makes the pack need the user's confirmation before `attach` installs it (exit 3):
//!   hooks, MCP servers, dependencies, parts that run code on their own (`runs_code`), a folder
//!   that cannot be read in full, or a contents list that is not complete.
//! - The confirmation is a digest of what was inspected: the facts printed, the marketplace
//!   entries as read, and every file of the pack folder (its path and the hash of its bytes, up to
//!   [`MAX_WALK`] entries and [`MAX_HASH_BYTES`] bytes). The exit-3 object carries `digest` and
//!   `attach --confirm <digest>` installs only while the pack still hashes to it. It binds the
//!   consent to the folder `claude` has on disk (the marketplace clone, or the installed copy);
//!   it cannot cover what `claude` fetches later for a source it does not store there.
//! - Output is one JSON object on stdout. Exit codes: 0 done; 1 `claude` failed or is missing,
//!   or nothing to detach; 2 usage; 3 confirmation needed, or the installed copy did not match,
//!   could not be found or checked, or two copies are installed at this scope and project.
//!
//! Names and descriptions come from files and marketplaces nobody here controls, so they are
//! cut to one line of at most [`MAX_DESC`] characters without markup or invisible characters
//! before they are printed.
#![forbid(unsafe_code)]

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anthology_core::{Env, sys};
use anthology_memory::notes::parse_text_ok;
use anthology_pycompat::json::{self, Int, Map, Value};
use sha2::{Digest, Sha256};

use crate::compat;
use crate::project;

/// Printed with exit 3: the pack needs the user's confirmation before it is installed.
pub const CONFIRM: &str = "This pack brings hooks, MCP servers, dependencies or code that runs on its own, or its contents could not be read in full before install. Ask the user, then run attach again with --confirm and the digest in this object. If \"truncated\" is true, the pack was too large to read in full and the digest covers only part of it; say so to the user.";
/// Printed after attach and detach.
pub const RELOAD_NOTE: &str = "Restart Claude Code (or reload plugins) so new agents see the change; running agents keep what they loaded.";
/// Printed when the `claude` binary cannot be started.
pub const NOT_FOUND: &str = "claude not found (install Claude Code, or set CLAUDE_BIN)";

/// How long one `claude` call may run.
const CLAUDE_LIMIT: Duration = Duration::from_secs(180);
/// How long to wait for the pipes after the child has gone (a grandchild may hold them open).
const PIPE_GRACE: Duration = Duration::from_secs(1);
/// Names listed from one folder; a folder with more counts as holding hooks.
pub const MAX_SCAN: usize = 200;
/// Entries the walk of a pack folder looks at; a folder with more counts as holding hooks.
pub const MAX_WALK: usize = 5000;
/// Folder depth the walk goes to; a deeper folder counts as holding hooks.
pub const MAX_DEPTH: usize = 16;
/// Bytes the walk reads in all, to fingerprint a pack; a folder with more counts as holding hooks.
pub const MAX_HASH_BYTES: u64 = 64 * 1024 * 1024;
/// Bytes read of a skill, an agent file or a frontmatter.
const MAX_FILE: u64 = 8192;
/// Bytes read of a plugin manifest; a longer one is not trusted to be free of hooks.
const MAX_DOC: u64 = 65536;
/// Bytes read of a marketplace manifest.
const MAX_MARKET: u64 = 4 * 1024 * 1024;
/// Characters of one description, the ellipsis included.
pub const MAX_DESC: usize = 200;
/// Longest skill or agent name.
const MAX_NAME: usize = 64;
/// Longest part of a pack name (`name` or `marketplace`).
const MAX_PART: usize = 64;
/// Longest search word.
const MAX_WORD: usize = 64;
/// Matches `find` lists.
const MAX_MATCHES: usize = 10;

// --- running claude ---------------------------------------------------------------------

/// What one `claude` call produced. Code 127: it could not be started; 124: it ran past the
/// limit and was killed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOut {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// The seam for the `claude` binary: arguments (without the program) and the folder to run in.
pub struct PackDeps<'a> {
    pub claude: &'a dyn Fn(&[String], &Path) -> RunOut,
}

/// `CLAUDE_BIN` if set and not empty, else `claude`.
pub fn claude_bin(env: &Env) -> String {
    match env.get("CLAUDE_BIN") {
        Some(bin) if !bin.is_empty() => bin.to_string(),
        _ => "claude".to_string(),
    }
}

fn default_claude(args: &[String], dir: &Path) -> RunOut {
    run_claude(&claude_bin(&Env::from_process()), args, dir, CLAUDE_LIMIT)
}

impl Default for PackDeps<'static> {
    /// The real binary, in the caller's environment, with a 180 s limit per call.
    fn default() -> Self {
        PackDeps {
            claude: &default_claude,
        }
    }
}

/// Collects a child's pipe on a thread, so a full pipe never stalls the child.
struct Capture {
    buf: Arc<Mutex<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
}

impl Capture {
    fn start<R: Read + Send + 'static>(pipe: Option<R>) -> Capture {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&buf);
        let reader = pipe.map(|mut pipe| {
            thread::spawn(move || {
                let mut chunk = [0u8; 8192];
                while let Ok(n) = pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut bytes = sink.lock().unwrap_or_else(PoisonError::into_inner);
                    bytes.extend_from_slice(&chunk[..n]);
                }
            })
        });
        Capture { buf, reader }
    }

    fn finish(self) -> String {
        let end = Instant::now() + PIPE_GRACE;
        if let Some(reader) = &self.reader {
            while !reader.is_finished() && Instant::now() < end {
                thread::sleep(Duration::from_millis(5));
            }
        }
        let bytes = self.buf.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Runs `bin args` in `dir` with the caller's environment and no stdin, killing it, and
/// everything it started, at `limit`. The child leads its own session, so its group is its own.
pub fn run_claude(bin: &str, args: &[String], dir: &Path, limit: Duration) -> RunOut {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    sys::new_session(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => {
            return RunOut {
                code: 127,
                stdout: String::new(),
                stderr: e.to_string(),
            };
        }
    };
    let stdout = Capture::start(child.stdout.take());
    let stderr = Capture::start(child.stderr.take());
    let deadline = Instant::now() + limit;
    // `exited` does not reap the child. While it answers (`Ok`), the child is still ours, running
    // or a zombie, so its pid is not free and names no other process's group: the group can be
    // killed. After an `Err` the pid is not ours to signal (the child is gone or was never one).
    let code = loop {
        let state = sys::exited(child.id());
        if matches!(state, Ok(false)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        if state.is_ok() {
            sys::kill_group(child.id());
        }
        let code = match state {
            Ok(true) => child.wait().ok().and_then(|s| s.code()).unwrap_or(1),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                if matches!(state, Ok(false)) { 124 } else { 1 }
            }
        };
        break code;
    };
    RunOut {
        code,
        stdout: stdout.finish(),
        stderr: stderr.finish(),
    }
}

// --- reading a pack folder --------------------------------------------------------------

/// One skill of a pack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
}

/// What a pack folder holds, read from files only. `hooks` and `mcp_servers` are also true when
/// the folder could not be read in full, so a true flag is never a proof of what the pack has,
/// only that nothing here proves it has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub skills: Vec<SkillInfo>,
    pub agents: Vec<String>,
    pub hooks: bool,
    pub mcp_servers: bool,
    /// The names of the packs it depends on (a dependency is installed with it).
    pub dependencies: Vec<String>,
    /// What runs code on its own, or changes how Claude Code behaves, besides hooks and MCP
    /// servers, named by the key or folder that brings it: `bin` (a `bin/` folder or `binaries`),
    /// `channels`, `experimental`, `fileSuggestion`, `hljsLanguages`, `keybindings`, `lsp`,
    /// `monitors`, `outputStyles`, `settings`, `statusLine`, `syntaxHighlighting`, `themes`,
    /// `userConfig`, `workflows`; sorted.
    pub runs_code: Vec<String>,
    /// A hash of every file of the folder ([`walk_pack`]); empty when there was no folder.
    pub fingerprint: String,
    /// The walk stopped at a limit, so `fingerprint` (and the digest) cover only part of the
    /// folder.
    pub truncated: bool,
}

/// At most `max` bytes of a regular file, as text; `None` when it is not a regular file (a pipe
/// would block), cannot be read, or is a symlink and `follow` is off.
fn read_prefix(path: &Path, max: u64, follow: bool) -> Option<String> {
    let meta = if follow {
        fs::metadata(path)
    } else {
        fs::symlink_metadata(path)
    };
    if !meta.ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(max)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The names of a folder, sorted, and whether the list is incomplete: more than [`MAX_SCAN`]
/// names, a name that is not UTF-8, an entry or folder that cannot be read, or (with `follow`
/// off) a symlink in place of the folder, whose target is then not read. A folder that does not
/// exist, or is not a folder, is complete and empty.
fn names_in(dir: &Path, follow: bool) -> (Vec<String>, bool) {
    let meta = if follow {
        fs::metadata(dir)
    } else {
        fs::symlink_metadata(dir)
    };
    match meta {
        Err(e) => return (Vec::new(), e.kind() != ErrorKind::NotFound),
        Ok(m) if m.file_type().is_symlink() => return (Vec::new(), true),
        Ok(m) if !m.is_dir() => return (Vec::new(), false),
        Ok(_) => {}
    }
    let Ok(read) = fs::read_dir(dir) else {
        return (Vec::new(), true);
    };
    let (mut names, mut incomplete) = (Vec::new(), false);
    for entry in read.take(MAX_SCAN + 1) {
        match entry.map(|e| e.file_name().into_string()) {
            Ok(Ok(name)) if names.len() < MAX_SCAN => names.push(name),
            _ => incomplete = true,
        }
    }
    names.sort();
    (names, incomplete)
}

/// A skill, agent or pack part: ASCII letters and digits, `-`, `_`, `.` and `:`, no spaces.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

/// Characters that never reach the output: markup and code marks, control characters, and the
/// invisible and direction-changing ones that can hide or reorder text.
fn is_stripped(c: char) -> bool {
    matches!(c, '<' | '>' | '`')
        || c.is_control()
        || matches!(
            c,
            '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}'
        )
}

/// One line, whitespace folded, [`is_stripped`] characters dropped, at most [`MAX_DESC`]
/// characters (an ellipsis ends a cut line).
fn clean(text: &str) -> String {
    let one: String = text
        .split_whitespace()
        .map(|w| w.chars().filter(|c| !is_stripped(*c)).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if one.chars().count() <= MAX_DESC {
        return one;
    }
    let head: String = one.chars().take(MAX_DESC - 1).collect();
    format!("{}…", head.trim_end())
}

/// Whether one frontmatter line could declare a `hooks` key, in any spelling YAML allows: plain,
/// quoted, with spaces before the colon, in a flow mapping, as `? hooks`, or hidden behind an
/// escape. There is no YAML reader in this crate, so the check errs toward yes; a sentence that
/// merely mentions hooks (`runs git hooks`) is not a key and passes.
fn hooks_key(line: &str) -> bool {
    // a double-quoted key can fold over lines: its first line then ends in a backslash
    if line.trim_end().ends_with('\\') {
        return true;
    }
    let line = line.to_ascii_lowercase();
    if line.contains("\\u") || line.contains("\\x") {
        return true;
    }
    if line.trim_start().starts_with('?') && line.contains("hooks") {
        return true;
    }
    let mut rest = line.as_str();
    while let Some(at) = rest.find("hooks") {
        rest = &rest[at + "hooks".len()..];
        if rest
            .trim_start_matches(['"', '\'', ' ', '\t'])
            .starts_with(':')
        {
            return true;
        }
    }
    false
}

/// Whether the frontmatter of `text` could declare hooks ([`hooks_key`]). A frontmatter that does
/// not end inside the text read cannot be checked, so it counts as declaring them.
///
/// Claude Code's loader opens the frontmatter at `---` and white space (its `\s` includes
/// U+FEFF, which Rust's `trim` does not) and closes it at the first `---` it finds after that,
/// anywhere. This reads the opener the same loose way and closes only at a line of `---` with
/// nothing but spaces, tabs, returns or U+FEFF after it. That is later than the loader closes (or
/// the same), so a hooks key the loader sees is never skipped; the price is that text after a
/// `---` that the loader took as the end may be flagged too, which only asks the user.
fn declares_hooks(text: &str) -> bool {
    let loose = |c: char| c.is_whitespace() || c == '\u{feff}';
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(|l| l.trim_matches(loose)) != Some("---") {
        return false;
    }
    for line in lines {
        if line.trim_end_matches([' ', '\t', '\r', '\u{feff}']) == "---" {
            return false;
        }
        if hooks_key(line) {
            return true;
        }
    }
    true
}

/// The skill a `SKILL.md` text gives; `folder` names it when the frontmatter does not.
fn skill_from(text: &str, folder: &str) -> Option<SkillInfo> {
    let (info, _) = parse_text_ok(text, folder);
    is_name(&info.name).then(|| SkillInfo {
        name: info.name,
        description: clean(&info.description),
    })
}

/// The skills under `dir` (one folder each, with a `SKILL.md`) and whether the list of folders
/// is incomplete ([`names_in`]).
fn skills_in(dir: &Path, follow: bool) -> (Vec<SkillInfo>, bool) {
    let (folders, incomplete) = names_in(dir, follow);
    let skills = folders
        .iter()
        .filter_map(|folder| {
            let file = dir.join(folder).join("SKILL.md");
            skill_from(&read_prefix(&file, MAX_FILE, follow)?, folder)
        })
        .collect();
    (skills, incomplete)
}

/// Adds one record to a running hash: a tag, the path and a detail, each with its length, so two
/// different lists of records never hash alike.
fn mix(hash: &mut Sha256, tag: u8, path: &[u8], detail: &[u8]) {
    hash.update([tag]);
    hash.update((path.len() as u64).to_le_bytes());
    hash.update(path);
    hash.update((detail.len() as u64).to_le_bytes());
    hash.update(detail);
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn relative(root: &Path, path: &Path) -> Vec<u8> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.as_os_str().as_bytes().to_vec()
}

/// The SHA-256 of the file at `path`, read whole, and its first [`MAX_FILE`] bytes. `budget` is
/// the bytes the walk may still read; `Err(true)` means it ran out, `Err(false)` that the file
/// could not be read.
fn hash_file(path: &Path, budget: &mut u64) -> Result<(Vec<u8>, Vec<u8>), bool> {
    // never through a link and never blocking, even if the entry was swapped for one after the
    // walk looked at it
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| false)?;
    let (mut hash, mut head, mut chunk) = (Sha256::new(), Vec::new(), [0u8; 65536]);
    loop {
        let n = file.read(&mut chunk).map_err(|_| false)?;
        if n == 0 {
            break;
        }
        *budget = budget.checked_sub(n as u64).ok_or(true)?;
        hash.update(&chunk[..n]);
        let room = (MAX_FILE as usize).saturating_sub(head.len());
        head.extend_from_slice(&chunk[..n.min(room)]);
    }
    Ok((hash.finalize().to_vec(), head))
}

/// What a walk of a pack folder found.
struct Walked {
    /// It cannot say the folder holds no hooks.
    hooks: bool,
    /// A SHA-256 over every entry it met: path, kind, and for a file the hash of its bytes.
    fingerprint: String,
    /// It stopped at a limit ([`MAX_WALK`], [`MAX_DEPTH`], [`MAX_HASH_BYTES`]), so the
    /// fingerprint covers only part of the folder.
    truncated: bool,
}

/// Walks the folder `root` and says whether it cannot show it holds no hooks: it found a symlink
/// or an entry that is neither a file nor a folder, could not read something, met a name that is
/// not UTF-8, went past [`MAX_WALK`] entries, [`MAX_DEPTH`] levels or [`MAX_HASH_BYTES`] bytes, or
/// found a Markdown file whose frontmatter could declare hooks. Links are never followed (a link
/// counts by its target text). Every file is read whole into the fingerprint, so a change to any
/// byte of it, hooks, servers, scripts or text, changes the digest that confirms the pack. The
/// `.git` folder at the top is git bookkeeping that Claude Code never loads, and is skipped.
///
/// A limit sets `truncated`, and then the fingerprint is partial. A folder is sorted by name
/// before it is walked, except that one with more than [`MAX_WALK`] entries is cut at that many in
/// the order the file system lists them, before sorting, so which entries a limit leaves out
/// depends on that order and two reads of such a folder can differ.
fn walk_pack(root: &Path) -> Walked {
    let mut all = Sha256::new();
    let mut truncated = false;
    let (mut hooks, mut seen, mut budget) = (false, 0usize, MAX_HASH_BYTES);
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    'walk: while let Some((dir, depth)) = stack.pop() {
        let mut entries = Vec::new();
        match fs::read_dir(&dir) {
            Ok(read) => {
                for entry in read.take(MAX_WALK + 1) {
                    match entry {
                        Ok(entry) => entries.push(entry),
                        Err(_) => {
                            hooks = true;
                            mix(&mut all, b'E', &relative(root, &dir), b"");
                        }
                    }
                }
            }
            Err(_) => {
                hooks = true;
                mix(&mut all, b'R', &relative(root, &dir), b"");
                continue;
            }
        }
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name();
            if depth == 0 && name == ".git" {
                continue;
            }
            seen += 1;
            if seen > MAX_WALK {
                (hooks, truncated) = (true, true);
                mix(&mut all, b'T', b"", b"");
                break 'walk;
            }
            let path = entry.path();
            let rel = relative(root, &path);
            hooks |= name.to_str().is_none();
            match entry.file_type() {
                Err(_) => {
                    hooks = true;
                    mix(&mut all, b'?', &rel, b"");
                }
                Ok(kind) if kind.is_symlink() => {
                    hooks = true;
                    let target = fs::read_link(&path).unwrap_or_default();
                    mix(&mut all, b'L', &rel, target.as_os_str().as_bytes());
                }
                Ok(kind) if kind.is_dir() => {
                    mix(&mut all, b'D', &rel, b"");
                    if depth + 1 > MAX_DEPTH {
                        (hooks, truncated) = (true, true);
                        mix(&mut all, b'T', &rel, b"");
                    } else {
                        stack.push((path, depth + 1));
                    }
                }
                Ok(kind) if kind.is_file() => match hash_file(&path, &mut budget) {
                    Ok((file_hash, head)) => {
                        mix(&mut all, b'F', &rel, &file_hash);
                        let md = name.to_string_lossy().to_ascii_lowercase();
                        if md.ends_with(".md") {
                            hooks |= declares_hooks(&String::from_utf8_lossy(&head));
                        }
                    }
                    Err(out_of_budget) => {
                        hooks = true;
                        mix(&mut all, b'U', &rel, b"");
                        if out_of_budget {
                            truncated = true;
                            break 'walk;
                        }
                    }
                },
                Ok(_) => {
                    hooks = true;
                    mix(&mut all, b'O', &rel, b"");
                }
            }
        }
    }
    Walked {
        hooks,
        fingerprint: hex(all.finalize()),
        truncated,
    }
}

/// Everything a manifest or a marketplace entry says that matters here.
#[derive(Default)]
struct Found {
    hooks: bool,
    mcp: bool,
    dependencies: Vec<String>,
    runs: BTreeSet<&'static str>,
    skill_paths: Vec<String>,
    agent_paths: Vec<String>,
    command_paths: Vec<String>,
}

/// A dependency's name; `?` when the entry does not give one.
fn dependency_name(v: &Value) -> String {
    let name = match v {
        Value::Str(s) => clean(s),
        Value::Object(o) => o
            .get("name")
            .and_then(Value::as_str)
            .map(clean)
            .unwrap_or_default(),
        _ => String::new(),
    };
    if name.is_empty() { "?".into() } else { name }
}

/// The paths of a `skills`, `agents` or `commands` field: a string or a list of strings; `None`
/// for anything else.
fn paths_of(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::Str(s) => Some(vec![s.clone()]),
        Value::Array(items) => items
            .iter()
            .map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => None,
    }
}

/// Reads the keys of a manifest or a marketplace entry into `f`. A key counts by being there,
/// whatever its value: only `dependencies` with nothing in it is left out.
fn scan_fields(m: &Map, f: &mut Found) {
    f.hooks |= m.contains_key("hooks");
    f.mcp |= m.contains_key("mcpServers");
    match m.get("dependencies") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => f.dependencies.extend(items.iter().map(dependency_name)),
        Some(Value::Object(o)) => f.dependencies.extend(o.iter().map(|(k, _)| clean(k))),
        Some(other) => f.dependencies.push(dependency_name(other)),
    }
    // Keys that run code or change how Claude Code behaves. `binaries` fetches executables into
    // bin/ at install. `settings`, `statusLine`, `fileSuggestion` and `keybindings` set Claude's
    // own configuration (a status line and a file suggester are commands). `userConfig` asks the
    // user for values that hooks and servers then receive. `outputStyles`, `themes`,
    // `syntaxHighlighting` and `hljsLanguages` change what Claude writes or how the terminal
    // renders, and the last two can carry code. The list is read off Claude Code 2.1.332, which
    // has no published schema to check it against.
    for (key, what) in [
        ("monitors", "monitors"),
        ("lspServers", "lsp"),
        ("channels", "channels"),
        ("binaries", "bin"),
        ("settings", "settings"),
        ("statusLine", "statusLine"),
        ("fileSuggestion", "fileSuggestion"),
        ("keybindings", "keybindings"),
        ("userConfig", "userConfig"),
        ("outputStyles", "outputStyles"),
        ("themes", "themes"),
        ("syntaxHighlighting", "syntaxHighlighting"),
        ("hljsLanguages", "hljsLanguages"),
    ] {
        if m.contains_key(key) {
            f.runs.insert(what);
        }
    }
    match m.get("experimental") {
        None | Some(Value::Null) => {}
        Some(Value::Object(o)) => {
            for (key, _) in o.iter() {
                f.runs.insert(match key {
                    "monitors" => "monitors",
                    "channels" => "channels",
                    _ => "experimental",
                });
            }
        }
        Some(_) => {
            f.runs.insert("experimental");
        }
    }
    for (key, into) in [
        ("skills", &mut f.skill_paths),
        ("agents", &mut f.agent_paths),
        ("commands", &mut f.command_paths),
    ] {
        match m.get(key).map(paths_of) {
            None => {}
            Some(Some(paths)) => into.extend(paths),
            Some(None) => f.hooks = true,
        }
    }
}

/// A path a manifest names, inside the pack folder `dir`: `Ok(Some)` for an existing one,
/// `Ok(None)` for one that is not there, `Err` for one that is absolute, leaves the folder with
/// `..`, goes through a symlink or cannot be looked at.
fn custom_path(dir: &Path, rel: &str) -> Result<Option<PathBuf>, ()> {
    let rel = Path::new(rel);
    if rel.is_absolute() {
        return Err(());
    }
    let mut path = dir.to_path_buf();
    for part in rel.components() {
        match part {
            Component::Normal(name) => path.push(name),
            Component::CurDir => continue,
            _ => return Err(()),
        }
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => return Err(()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(()),
        }
    }
    Ok(Some(path))
}

fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn push_skill(skills: &mut Vec<SkillInfo>, skill: SkillInfo) {
    if !skills.iter().any(|s| s.name == skill.name) {
        skills.push(skill);
    }
}

/// What the pack folder `dir` holds, with the keys of its marketplace entry `entry` (a
/// marketplace can describe a plugin that has no `plugin.json`). Either may be missing.
fn scan(dir: Option<&Path>, entry: Option<&Map>) -> Contents {
    let mut found = Found::default();
    let mut c = Contents::default();
    if let Some(entry) = entry {
        scan_fields(entry, &mut found);
    }
    if let Some(dir) = dir {
        scan_folder(dir, &mut c, &mut found);
    }
    c.hooks |= found.hooks;
    c.mcp_servers |= found.mcp;
    c.dependencies = found.dependencies;
    c.runs_code = found.runs.iter().map(|s| s.to_string()).collect();
    c
}

/// The files and folders of the pack folder `dir`, into `c` and `f`.
fn scan_folder(dir: &Path, c: &mut Contents, f: &mut Found) {
    let (skills, incomplete) = skills_in(&dir.join("skills"), false);
    f.hooks |= incomplete;
    for skill in skills {
        push_skill(&mut c.skills, skill);
    }
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("skill");
    if let Some(text) = read_prefix(&dir.join("SKILL.md"), MAX_FILE, false)
        && let Some(skill) = skill_from(&text, folder)
    {
        push_skill(&mut c.skills, skill);
    }
    let (files, incomplete) = names_in(&dir.join("agents"), false);
    f.hooks |= incomplete;
    c.agents = files
        .iter()
        .filter_map(|file| file.strip_suffix(".md"))
        .filter(|stem| is_name(stem))
        .map(str::to_string)
        .collect();
    f.hooks |= exists(&dir.join("hooks/hooks.json"));
    f.mcp |= exists(&dir.join(".mcp.json"));
    for (rel, what) in [
        (".lsp.json", "lsp"),
        ("monitors/monitors.json", "monitors"),
        ("bin", "bin"),
        ("workflows", "workflows"),
        ("settings.json", "settings"),
        ("output-styles", "outputStyles"),
        ("themes", "themes"),
    ] {
        if exists(&dir.join(rel)) {
            f.runs.insert(what);
        }
    }

    let manifest = dir.join(".claude-plugin/plugin.json");
    match fs::symlink_metadata(&manifest) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Ok(m) if m.is_file() && m.len() <= MAX_DOC => {
            let parsed = read_prefix(&manifest, MAX_DOC, false)
                .and_then(|t| json::loads(&t).ok())
                .and_then(Value::into_object);
            match parsed {
                Some(map) => scan_fields(&map, f),
                None => (f.hooks, f.mcp) = (true, true),
            }
        }
        _ => (f.hooks, f.mcp) = (true, true),
    }

    // paths the manifest or entry names: listed when they hold skills or agents, and anything
    // that leaves the folder or cannot be looked at is not provable
    for rel in std::mem::take(&mut f.skill_paths) {
        match custom_path(dir, &rel) {
            Ok(None) => {}
            Ok(Some(path)) => {
                let (skills, incomplete) = skills_in(&path, false);
                f.hooks |= incomplete;
                let own = read_prefix(&path.join("SKILL.md"), MAX_FILE, false);
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("skill");
                let own = own.and_then(|t| skill_from(&t, name));
                for skill in skills.into_iter().chain(own) {
                    push_skill(&mut c.skills, skill);
                }
            }
            Err(()) => f.hooks = true,
        }
    }
    for rel in std::mem::take(&mut f.agent_paths) {
        match custom_path(dir, &rel) {
            Ok(None) => {}
            Ok(Some(path)) => {
                let (files, incomplete) = names_in(&path, false);
                f.hooks |= incomplete;
                let own = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(str::to_string);
                for file in files.into_iter().chain(own) {
                    let Some(stem) = file.strip_suffix(".md") else {
                        continue;
                    };
                    if is_name(stem) && !c.agents.iter().any(|a| a == stem) {
                        c.agents.push(stem.to_string());
                    }
                }
            }
            Err(()) => f.hooks = true,
        }
    }
    for rel in std::mem::take(&mut f.command_paths) {
        f.hooks |= custom_path(dir, &rel).is_err();
    }

    let walked = walk_pack(dir);
    f.hooks |= walked.hooks;
    c.fingerprint = walked.fingerprint;
    c.truncated = walked.truncated;
}

/// What the pack folder `dir` holds, read as files only and never through a symlink: its skills
/// and agents (also at the paths the manifest names, and a `SKILL.md` at the top), whether it
/// brings hooks or MCP servers, the packs it depends on, and what else runs code on its own.
///
/// Hooks and servers are declared in `hooks/hooks.json` or `.mcp.json`, in the manifest
/// (`.claude-plugin/plugin.json`), or in the frontmatter of any Markdown file under the folder.
/// A flag is also set when the inspection cannot prove there is none: a manifest that cannot be
/// read or parsed, a symlink, a folder or name list that is cut short or odd ([`MAX_SCAN`],
/// [`MAX_WALK`], [`MAX_DEPTH`]), a path in the manifest that leaves the folder, or a Markdown
/// frontmatter that does not end in the first 8 KiB.
pub fn inspect_dir(dir: &Path) -> Contents {
    scan(Some(dir), None)
}

// --- JSON out ---------------------------------------------------------------------------

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

fn skills_value(skills: &[SkillInfo]) -> Value {
    Value::Array(
        skills
            .iter()
            .map(|s| {
                object(vec![
                    ("name", text(&s.name)),
                    ("description", text(&s.description)),
                ])
            })
            .collect(),
    )
}

/// The `skills`, `agents`, `hooks` and `mcp_servers` pairs of a pack.
fn contents_pairs(c: &Contents) -> Vec<(&'static str, Value)> {
    vec![
        ("skills", skills_value(&c.skills)),
        (
            "agents",
            Value::Array(c.agents.iter().map(|a| text(a)).collect()),
        ),
        ("hooks", Value::Bool(c.hooks)),
        ("mcp_servers", Value::Bool(c.mcp_servers)),
        ("dependencies", strings_value(&c.dependencies)),
        ("runs_code", strings_value(&c.runs_code)),
        ("truncated", Value::Bool(c.truncated)),
    ]
}

fn strings_value(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| text(s)).collect())
}

/// A failed or unfinished command: its exit code and the JSON it prints.
struct Fail {
    code: i32,
    body: Value,
}

fn fail(code: i32, message: &str) -> Fail {
    Fail {
        code,
        body: object(vec![("error", text(message))]),
    }
}

fn choices(message: &str, choices: &[String]) -> Fail {
    let list = choices.iter().map(|c| text(c)).collect();
    Fail {
        code: 2,
        body: object(vec![
            ("error", text(message)),
            ("choices", Value::Array(list)),
        ]),
    }
}

// --- arguments --------------------------------------------------------------------------

/// A pack name: `name` or `name@marketplace`, each part 1-64 characters from `A-Za-z0-9._-`
/// that starts with a letter or digit.
fn valid_pack(spec: &str) -> bool {
    let part = |p: &str| {
        p.chars().count() <= MAX_PART
            && p.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    match spec.split_once('@') {
        Some((name, market)) => part(name) && part(market),
        None => part(spec),
    }
}

fn valid_word(word: &str) -> bool {
    let n = word.chars().count();
    (1..=MAX_WORD).contains(&n) && !word.chars().any(char::is_control)
}

struct Args {
    words: Vec<String>,
    /// The digest after `--confirm`, lower case.
    confirm: Option<String>,
    just_me: bool,
}

/// A digest as [`Inspected::digest`] prints it: 64 hex digits.
fn checked_digest(value: &str) -> Result<String, Fail> {
    if value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(value.to_ascii_lowercase())
    } else {
        Err(fail(
            2,
            "--confirm needs the digest an earlier attach printed (64 hex digits)",
        ))
    }
}

/// Splits `argv` into words and flags. `--json` is always accepted (it is the only format);
/// `--confirm <digest>` (or `--confirm=<digest>`) and `--just-me` only where `flags` lists them.
fn parse(argv: &[String], flags: &[&str]) -> Result<Args, Fail> {
    let mut args = Args {
        words: Vec::new(),
        confirm: None,
        just_me: false,
    };
    let mut rest = argv.iter();
    while let Some(arg) = rest.next() {
        let confirm_ok = flags.contains(&"--confirm");
        match arg.as_str() {
            "--json" => {}
            "--just-me" if flags.contains(&"--just-me") => args.just_me = true,
            "--confirm" if confirm_ok => match rest.next() {
                Some(value) => args.confirm = Some(checked_digest(value)?),
                None => return Err(checked_digest("").unwrap_err()),
            },
            other if confirm_ok && other.starts_with("--confirm=") => {
                args.confirm = Some(checked_digest(&other["--confirm=".len()..])?);
            }
            other if other.starts_with("--") => {
                return Err(fail(2, &format!("unknown option: {}", clean(other))));
            }
            other => args.words.push(other.to_string()),
        }
    }
    Ok(args)
}

/// The one pack name in `args`, checked.
fn one_pack(args: &Args, sub: &str) -> Result<String, Fail> {
    match args.words.as_slice() {
        [spec] if valid_pack(spec) => Ok(spec.clone()),
        [spec] => Err(fail(
            2,
            &format!(
                "not a pack name: {} (use name or name@marketplace: letters, digits, . _ -)",
                clean(spec)
            ),
        )),
        _ => Err(fail(
            2,
            &format!("skills {sub} needs one pack: <pack>[@marketplace]"),
        )),
    }
}

// --- what claude says -------------------------------------------------------------------

struct Ctx<'a> {
    cwd: &'a Path,
    deps: &'a PackDeps<'a>,
}

/// One entry of `claude plugin list --json`.
struct Installed {
    id: String,
    scope: String,
    enabled: bool,
    install_path: Option<PathBuf>,
    project_path: Option<PathBuf>,
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Anthology's own plugins are never packs: `anthology`, `anthology-<x>`.
fn is_ours(id: &str) -> bool {
    id.to_ascii_lowercase().starts_with("anthology")
}

impl Ctx<'_> {
    /// The repo top, where `claude plugin` runs; the folder itself outside a repo.
    fn top(&self) -> PathBuf {
        canonical(&project::repo_dir(self.cwd))
    }

    /// The repo top, or exit 2: attach and detach change a project's files.
    fn git_top(&self, sub: &str) -> Result<PathBuf, Fail> {
        compat::repo_top(self.cwd).ok_or_else(|| {
            fail(
                2,
                &format!("skills {sub} needs a git repository: run it inside the project"),
            )
        })
    }

    /// Runs `claude <args>` and returns its output when it exits 0.
    fn claude(&self, args: &[&str], dir: &Path) -> Result<RunOut, Fail> {
        let argv: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let run = (self.deps.claude)(&argv, dir);
        let what = args[..args.len().min(2)].join(" ");
        match run.code {
            0 => Ok(run),
            127 => Err(fail(1, NOT_FOUND)),
            124 => Err(fail(
                1,
                &format!(
                    "claude {what} timed out after {} seconds",
                    CLAUDE_LIMIT.as_secs()
                ),
            )),
            code => {
                let said = json::loads(run.stdout.trim())
                    .ok()
                    .and_then(Value::into_object)
                    .and_then(|m| m.get("message").and_then(Value::as_str).map(clean))
                    .filter(|m| !m.is_empty());
                let detail = said.unwrap_or_else(|| {
                    let raw = if run.stderr.trim().is_empty() {
                        &run.stdout
                    } else {
                        &run.stderr
                    };
                    clean(raw.lines().next().unwrap_or(""))
                });
                Err(fail(
                    1,
                    &format!("claude {what} failed (exit {code}): {detail}"),
                ))
            }
        }
    }

    /// Runs `claude <args>` and parses its stdout as JSON.
    fn claude_json(&self, args: &[&str], dir: &Path) -> Result<Value, Fail> {
        let run = self.claude(args, dir)?;
        json::loads(run.stdout.trim()).map_err(|_| {
            let what = args[..args.len().min(2)].join(" ");
            fail(
                1,
                &format!("claude {what} printed something that is not JSON"),
            )
        })
    }

    /// `claude plugin list --json`.
    fn installed(&self, dir: &Path) -> Result<Vec<Installed>, Fail> {
        let list = self.claude_json(&["plugin", "list", "--json"], dir)?;
        Ok(installed_from(&list))
    }
}

fn installed_from(list: &Value) -> Vec<Installed> {
    let Some(items) = list.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let m = item.as_object()?;
            let path = |key: &str| m.get(key).and_then(Value::as_str).map(PathBuf::from);
            Some(Installed {
                id: m.get("id")?.as_str()?.to_string(),
                scope: m.get("scope")?.as_str()?.to_string(),
                enabled: m.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                install_path: path("installPath"),
                project_path: path("projectPath"),
            })
        })
        .collect()
}

impl Installed {
    /// Installed at project or local scope for the repo at `top` (compared by canonical path;
    /// another repo that sees the same install lists it with its own `projectPath`).
    fn attached_to(&self, top: &Path) -> bool {
        matches!(self.scope.as_str(), "project" | "local")
            && self
                .project_path
                .as_deref()
                .is_none_or(|p| canonical(p) == top)
    }

    /// The pack name: the id before `@`.
    fn name(&self) -> &str {
        self.id.split('@').next().unwrap_or(&self.id)
    }
}

// --- list -------------------------------------------------------------------------------

fn list(ctx: &Ctx, args: &Args) -> Result<Value, Fail> {
    if !args.words.is_empty() {
        return Err(fail(2, "skills list takes no arguments"));
    }
    let top = ctx.top();
    let mut packs = Vec::new();
    for entry in ctx.installed(&top)? {
        if !entry.attached_to(&top) || is_ours(&entry.id) {
            continue;
        }
        let contents = entry
            .install_path
            .as_deref()
            .map(inspect_dir)
            .unwrap_or_default();
        let mut pairs = vec![
            ("id", text(&entry.id)),
            ("scope", text(&entry.scope)),
            ("enabled", Value::Bool(entry.enabled)),
        ];
        pairs.extend(contents_pairs(&contents));
        packs.push(object(pairs));
    }
    // the project's own folder is the user's: its links are followed, as Claude Code does
    let (own, _) = skills_in(&top.join(".claude/skills"), true);
    Ok(object(vec![
        ("packs", Value::Array(packs)),
        ("project_skills", skills_value(&own)),
    ]))
}

// --- find -------------------------------------------------------------------------------

struct Candidate {
    id: String,
    description: String,
    marketplace: String,
    installs: Option<i64>,
}

fn find(ctx: &Ctx, args: &Args) -> Result<Value, Fail> {
    if args.words.is_empty() {
        return Err(fail(2, "skills find needs at least one word to search for"));
    }
    if let Some(bad) = args.words.iter().find(|w| !valid_word(w)) {
        return Err(fail(
            2,
            &format!(
                "not a search word: {} (1 to {MAX_WORD} characters, no control characters)",
                clean(bad)
            ),
        ));
    }
    let top = ctx.top();
    let all = ctx.claude_json(&["plugin", "list", "--json", "--available"], &top)?;
    let section = |key: &str| all.as_object().and_then(|m| m.get(key)?.as_array());
    // usable here already: at user scope, or attached to this project
    let have: HashSet<String> = installed_from(&Value::Array(
        section("installed").cloned().unwrap_or_default(),
    ))
    .into_iter()
    .filter(|e| e.scope == "user" || e.attached_to(&top))
    .map(|e| e.id.to_ascii_lowercase())
    .collect();
    let words: Vec<String> = args.words.iter().map(|w| w.to_lowercase()).collect();

    let mut found = Vec::new();
    for item in section("available").into_iter().flatten() {
        let Some(m) = item.as_object() else { continue };
        let get = |key: &str| m.get(key).and_then(Value::as_str);
        let Some(id) = get("pluginId").filter(|id| valid_pack(id)) else {
            continue;
        };
        let (name, market) = id.split_once('@').unwrap_or((id, ""));
        let description = get("description").unwrap_or("");
        let haystack = format!("{} {description}", get("name").unwrap_or(name)).to_lowercase();
        if is_ours(id)
            || have.contains(&id.to_ascii_lowercase())
            || !words.iter().all(|w| haystack.contains(w.as_str()))
        {
            continue;
        }
        found.push(Candidate {
            id: id.to_string(),
            description: clean(description),
            marketplace: clean(get("marketplaceName").unwrap_or(market)),
            installs: m.get("installCount").and_then(Value::as_i64),
        });
    }
    found.sort_by(|a, b| {
        (Reverse(a.installs.unwrap_or(0)), &a.id).cmp(&(Reverse(b.installs.unwrap_or(0)), &b.id))
    });
    let more = found.len().saturating_sub(MAX_MATCHES);
    found.truncate(MAX_MATCHES);
    let matches = found
        .iter()
        .map(|c| {
            object(vec![
                ("id", text(&c.id)),
                ("description", text(&c.description)),
                ("marketplace", text(&c.marketplace)),
                (
                    "installs",
                    c.installs
                        .map_or(Value::Null, |n| Value::Int(Int::Small(n))),
                ),
            ])
        })
        .collect();
    Ok(object(vec![
        ("matches", Value::Array(matches)),
        ("more", Value::Int(Int::Small(more as i64))),
    ]))
}

// --- inspect ----------------------------------------------------------------------------

/// A pack looked up in an added marketplace, and what its folder holds.
struct Inspected {
    name: String,
    marketplace: String,
    inspectable: bool,
    /// The marketplace lists this name more than once; every entry was looked at and the
    /// contents are the sum, because there is no telling which one Claude Code installs.
    duplicate: bool,
    /// The marketplace entries as they were read (sorted-key JSON, with the manifest's
    /// `pluginRoot`), for the digest: the source, ref, sha and version of an entry whose folder
    /// could not be read show in no fact.
    entries: Vec<String>,
    contents: Contents,
}

fn add_new<T: PartialEq>(into: &mut Vec<T>, items: Vec<T>) {
    for item in items {
        if !into.contains(&item) {
            into.push(item);
        }
    }
}

impl Inspected {
    fn id(&self) -> String {
        format!("{}@{}", self.name, self.marketplace)
    }

    /// Anything the inspection cannot show to be harmless.
    fn needs_confirmation(&self) -> bool {
        let c = &self.contents;
        c.hooks
            || c.mcp_servers
            || !c.dependencies.is_empty()
            || !c.runs_code.is_empty()
            || !self.inspectable
            || self.duplicate
    }

    /// Adds what `other` (another entry of the same name) holds.
    fn merge(mut self, other: Inspected) -> Inspected {
        let (mine, theirs) = (&mut self.contents, other.contents);
        add_new(&mut mine.skills, theirs.skills);
        add_new(&mut mine.agents, theirs.agents);
        add_new(&mut mine.dependencies, theirs.dependencies);
        add_new(&mut mine.runs_code, theirs.runs_code);
        mine.runs_code.sort();
        mine.hooks |= theirs.hooks;
        mine.mcp_servers |= theirs.mcp_servers;
        mine.fingerprint.push_str(&theirs.fingerprint);
        mine.truncated |= theirs.truncated;
        self.inspectable &= other.inspectable;
        self.entries.extend(other.entries);
        self
    }

    /// A SHA-256, as 64 hex digits, of what was inspected: the facts (everything but the
    /// verdict), the marketplace entries as read, and a fingerprint of every file of the pack
    /// folder (path, kind and the hash of its bytes, up to [`MAX_WALK`] entries and
    /// [`MAX_HASH_BYTES`] bytes; past those limits the pack counts as holding hooks and the rest is
    /// not covered). The user's yes is for these contents, and `attach --confirm` checks it against
    /// the contents of the moment, so a pack that changed after the user looked asks again.
    fn digest(&self) -> String {
        let mut all = Sha256::new();
        let facts = json::dumps(&object(self.facts()), &json::PY_DEFAULT_SORTED);
        mix(&mut all, b'f', facts.as_bytes(), b"");
        for entry in &self.entries {
            mix(&mut all, b'e', entry.as_bytes(), b"");
        }
        mix(&mut all, b'w', self.contents.fingerprint.as_bytes(), b"");
        hex(all.finalize())
    }

    fn facts(&self) -> Vec<(&'static str, Value)> {
        let mut pairs = vec![
            ("id", text(&self.id())),
            ("marketplace", text(&self.marketplace)),
            ("inspectable", Value::Bool(self.inspectable)),
        ];
        pairs.extend(contents_pairs(&self.contents));
        pairs.push(("duplicate_entries", Value::Bool(self.duplicate)));
        pairs
    }

    /// The inspect object: the facts, the verdict and the digest.
    fn pairs(&self) -> Vec<(&'static str, Value)> {
        let mut pairs = self.facts();
        pairs.push(("needs_confirmation", Value::Bool(self.needs_confirmation())));
        pairs.push(("digest", text(&self.digest())));
        pairs
    }
}

/// The folder of a plugin whose marketplace `source` is the string `rel`, when it exists and
/// stays inside the marketplace folder `root` (symlinks resolved). A bare name (no `/`) is
/// joined to the manifest's `metadata.pluginRoot` first.
fn plugin_dir(root: &Path, plugin_root: Option<&str>, rel: &str) -> Option<PathBuf> {
    let inside = fs::canonicalize(root).ok()?;
    let mut path = root.to_path_buf();
    if !rel.contains('/')
        && !matches!(rel, "." | "..")
        && let Some(base) = plugin_root
    {
        path.push(base);
    }
    path.push(rel);
    let found = fs::canonicalize(path).ok()?;
    (found.starts_with(&inside) && found.is_dir()).then_some(found)
}

/// Looks up `spec` (`name` or `name@marketplace`) in the marketplaces Claude Code has added.
fn look_up(ctx: &Ctx, spec: &str) -> Result<Inspected, Fail> {
    let (name, wanted) = match spec.split_once('@') {
        Some((name, market)) => (name, Some(market)),
        None => (spec, None),
    };
    let top = ctx.top();
    let list = ctx.claude_json(&["plugin", "marketplace", "list", "--json"], &top)?;
    let mut hits = Vec::new();
    for item in list.as_array().into_iter().flatten() {
        let Some(m) = item.as_object() else { continue };
        let get = |key: &str| m.get(key).and_then(Value::as_str);
        let (Some(market), Some(location)) = (get("name"), get("installLocation")) else {
            continue;
        };
        if wanted.is_some_and(|w| w != market) {
            continue;
        }
        let location = Path::new(location);
        // a marketplace kept as one file has no folder a plugin could live in
        let (manifest, root) = if location.is_file() {
            (location.to_path_buf(), None)
        } else {
            (
                location.join(".claude-plugin/marketplace.json"),
                Some(location),
            )
        };
        let Some(doc) = read_prefix(&manifest, MAX_MARKET, false) else {
            continue;
        };
        let Some(doc) = json::loads(&doc).ok().and_then(Value::into_object) else {
            continue;
        };
        let plugin_root = doc
            .get("metadata")
            .and_then(Value::as_object)
            .and_then(|m| m.get("pluginRoot")?.as_str())
            .map(str::to_string);
        let entries: Vec<&Map> = doc
            .get("plugins")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .filter(|p| p.get("name").and_then(Value::as_str) == Some(name))
            .collect();
        let mut sum: Option<Inspected> = None;
        for plugin in entries.iter().copied() {
            let dir = match (plugin.get("source"), root) {
                (Some(Value::Str(rel)), Some(root)) => {
                    plugin_dir(root, plugin_root.as_deref(), rel)
                }
                _ => None,
            };
            // the entry's own keys count too: a plugin may have no plugin.json
            let one = Inspected {
                name: name.to_string(),
                marketplace: market.to_string(),
                inspectable: dir.is_some(),
                duplicate: false,
                entries: vec![format!(
                    "{}\n{plugin_root:?}",
                    json::dumps(&Value::Object(plugin.clone()), &json::PY_DEFAULT_SORTED)
                )],
                contents: scan(dir.as_deref(), Some(plugin)),
            };
            sum = Some(match sum {
                Some(earlier) => earlier.merge(one),
                None => one,
            });
        }
        if let Some(mut found) = sum {
            found.duplicate = entries.len() > 1;
            hits.push(found);
        }
    }
    match hits.len() {
        0 => Err(fail(
            1,
            &match wanted {
                Some(market) => format!("no pack named {name} in marketplace {market}"),
                None => format!(
                    "no pack named {name} in any marketplace Claude Code has added (the user adds one with claude plugin marketplace add <source>)"
                ),
            },
        )),
        1 => Ok(hits.remove(0)),
        _ => {
            let ids: Vec<String> = hits.iter().map(Inspected::id).collect();
            Err(choices(
                &format!("{name} is in several marketplaces: name one as {name}@<marketplace>"),
                &ids,
            ))
        }
    }
}

fn inspect(ctx: &Ctx, args: &Args) -> Result<Value, Fail> {
    let spec = one_pack(args, "inspect")?;
    Ok(object(look_up(ctx, &spec)?.pairs()))
}

// --- attach and detach ------------------------------------------------------------------

fn scope_of(args: &Args) -> &'static str {
    if args.just_me { "local" } else { "project" }
}

fn attach(ctx: &Ctx, args: &Args) -> Result<Value, Fail> {
    let spec = one_pack(args, "attach")?;
    if is_ours(&spec) {
        return Err(fail(
            2,
            "attach refuses anthology's own plugins: they are not skill packs",
        ));
    }
    let top = ctx.git_top("attach")?;
    let pack = look_up(ctx, &spec)?;
    // a digest that was given must match what is inspected now; one that is needed must be given
    let confirmed = args.confirm.as_deref() == Some(pack.digest().as_str());
    if (pack.needs_confirmation() || args.confirm.is_some()) && !confirmed {
        let mut pairs = pack.pairs();
        pairs.push(("confirm", text(CONFIRM)));
        return Err(Fail {
            code: 3,
            body: object(pairs),
        });
    }
    let (id, scope) = (pack.id(), scope_of(args));
    ctx.claude(
        &["plugin", "install", &id, "--scope", scope, "--json"],
        &top,
    )?;
    let verified = verify_install(ctx, &top, &pack, scope)?;
    let c = &pack.contents;
    Ok(object(vec![
        ("attached", text(&id)),
        ("scope", text(scope)),
        ("skills", skills_value(&c.skills)),
        ("hooks", Value::Bool(c.hooks)),
        ("mcp_servers", Value::Bool(c.mcp_servers)),
        ("dependencies", strings_value(&c.dependencies)),
        ("runs_code", strings_value(&c.runs_code)),
        ("truncated", Value::Bool(c.truncated)),
        ("verified", Value::Bool(verified)),
        ("note", text(RELOAD_NOTE)),
    ]))
}

/// Compares the copy `claude` just installed with what was inspected and confirmed: the same
/// fingerprint ([`walk_pack`]) of the folder at the install path `claude plugin list` gives.
/// `Ok(true)` when they match. `Ok(false)` when there is nothing to compare with: the pack's
/// folder could not be read before the install (a source `claude` fetches itself), the name was
/// listed more than once in the marketplace, the walk stopped at a limit and the fingerprint is
/// partial. A copy that differs, or that cannot be found or checked, is uninstalled and comes back
/// as exit 3: the files the user confirmed are not the files that were installed. Two copies at
/// this scope and project are exit 3 too, and nothing is removed: one of them may be the user's
/// own earlier install, so the error names them and gives the command to remove one by hand.
/// Measured on Claude Code 2.1.332, the installed copy of a relative-path source is a byte-for-byte
/// copy without a top-level `.git`.
fn verify_install(ctx: &Ctx, top: &Path, pack: &Inspected, scope: &str) -> Result<bool, Fail> {
    if !pack.inspectable || pack.duplicate || pack.contents.truncated {
        return Ok(false);
    }
    let id = pack.id();
    // What went wrong, and whether confirming again can help (only then is the confirm note given).
    let (problem, retry_helps) = match ctx.installed(top) {
        Err(_) => (
            "claude plugin list failed after the install, so the installed copy was not checked",
            true,
        ),
        Ok(all) => {
            let mut mine: Vec<Installed> = all
                .into_iter()
                .filter(|e| e.id == id && e.scope == scope && e.attached_to(top))
                .collect();
            if mine.len() > 1 {
                let error = format!(
                    "{} copies of {id} are installed at {scope} scope in {}, so the install cannot be checked against the copy you confirmed. Nothing was removed: one copy may be your own earlier install. To remove the copy you do not want, run claude plugin uninstall {id} --scope {scope} yourself.",
                    mine.len(),
                    top.display()
                );
                let mut pairs = pack.pairs();
                pairs.push(("error", text(&error)));
                return Err(Fail {
                    code: 3,
                    body: object(pairs),
                });
            }
            match mine.pop().and_then(|e| e.install_path) {
                None => (
                    "could not find the installed copy to check it against the pack that was inspected",
                    true,
                ),
                Some(path) => {
                    let now = walk_pack(&path);
                    if !now.truncated && now.fingerprint == pack.contents.fingerprint {
                        return Ok(true);
                    }
                    (
                        "the installed copy differs from the pack that was inspected",
                        false,
                    )
                }
            }
        }
    };
    let undone = ctx.claude(
        &["plugin", "uninstall", &id, "--scope", scope, "--json"],
        top,
    );
    let outcome = if undone.is_ok() {
        "It was uninstalled.".to_string()
    } else {
        format!("Removing it failed: run claude plugin uninstall {id} --scope {scope} yourself.")
    };
    let advice = if retry_helps {
        ""
    } else {
        " Running attach again with --confirm will not help: the copy claude installs does not match the inspected pack."
    };
    let mut pairs = pack.pairs();
    pairs.push(("error", text(&format!("{problem}. {outcome}{advice}"))));
    if retry_helps {
        pairs.push(("confirm", text(CONFIRM)));
    }
    Err(Fail {
        code: 3,
        body: object(pairs),
    })
}

fn detach(ctx: &Ctx, args: &Args) -> Result<Value, Fail> {
    let spec = one_pack(args, "detach")?;
    let top = ctx.git_top("detach")?;
    let scope = scope_of(args);
    let hits: Vec<String> = ctx
        .installed(&top)?
        .into_iter()
        .filter(|e| e.scope == scope && e.attached_to(&top) && !is_ours(&e.id))
        .filter(|e| {
            if spec.contains('@') {
                e.id == spec
            } else {
                e.name() == spec
            }
        })
        .map(|e| e.id)
        .collect();
    let id = match hits.as_slice() {
        [] => {
            return Err(fail(
                1,
                &format!("{spec} is not attached to this project at {scope} scope"),
            ));
        }
        [only] => only.clone(),
        _ => {
            return Err(choices(
                &format!("{spec} is attached from several marketplaces: name one"),
                &hits,
            ));
        }
    };
    ctx.claude(
        &["plugin", "uninstall", &id, "--scope", scope, "--json"],
        &top,
    )?;
    Ok(object(vec![
        ("detached", text(&id)),
        ("scope", text(scope)),
        ("note", text(RELOAD_NOTE)),
    ]))
}

// --- entry point ------------------------------------------------------------------------

fn run(argv: &[String], cwd: &Path, deps: &PackDeps<'_>) -> Result<Value, Fail> {
    let ctx = Ctx { cwd, deps };
    let Some((sub, rest)) = argv.split_first() else {
        return Err(fail(
            2,
            "skills needs one of: list, find, inspect, attach, detach",
        ));
    };
    match sub.as_str() {
        "list" => list(&ctx, &parse(rest, &[])?),
        "find" => find(&ctx, &parse(rest, &[])?),
        "inspect" => inspect(&ctx, &parse(rest, &[])?),
        "attach" => attach(&ctx, &parse(rest, &["--just-me", "--confirm"])?),
        "detach" => detach(&ctx, &parse(rest, &["--just-me"])?),
        other => Err(fail(
            2,
            &format!(
                "unknown skills command: {} (use list, find, inspect, attach or detach)",
                clean(other)
            ),
        )),
    }
}

/// `anthology skills <argv>` in `cwd`: (exit code, stdout, stderr). Stdout is one JSON object.
/// The `claude` binary is whatever `deps` runs (see [`claude_bin`] for the default's choice), so
/// `env` is not read here; it keeps the entry point shaped like `setup::main`.
pub fn main(argv: &[String], env: &Env, cwd: &Path, deps: &PackDeps<'_>) -> (i32, String, String) {
    let _ = env;
    let (code, body) = match run(argv, cwd, deps) {
        Ok(body) => (0, body),
        Err(f) => (f.code, f.body),
    };
    (
        code,
        json::dumps(&body, &json::PY_DEFAULT) + "\n",
        String::new(),
    )
}
