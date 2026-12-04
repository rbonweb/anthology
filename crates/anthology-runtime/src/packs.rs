//! `anthology skills list|find|inspect|attach|detach`: skill packs are ordinary Claude Code
//! plugins, so this wraps the `claude plugin` CLI and reads pack folders as files only.
//!
//! - The `claude` binary is `$CLAUDE_BIN` if set, else `claude` ([`claude_bin`]). Arguments go to
//!   it as argv, never through a shell, and a pack or search word is checked first.
//! - Inspecting a pack ([`inspect_dir`]) reads `skills/*/SKILL.md`, `agents/*.md`, `hooks/`,
//!   `.mcp.json` and the plugin manifest as data; it never runs anything a pack ships. A pack
//!   that brings hooks or MCP servers, or whose folder cannot be read before install, needs the
//!   user's yes before `attach` installs it (exit 3).
//! - Output is one JSON object on stdout. Exit codes: 0 done; 1 `claude` failed or is missing,
//!   or nothing to detach; 2 usage; 3 confirmation needed.
//!
//! Names and descriptions come from files and marketplaces nobody here controls, so they are
//! cut to one line of at most [`MAX_DESC`] characters without markup or invisible characters
//! before they are printed.
#![forbid(unsafe_code)]

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_memory::notes::parse_text_ok;
use anthology_pycompat::json::{self, Int, Map, Value};

use crate::compat;
use crate::project;

/// Printed with exit 3: the pack needs the user's yes before it is installed.
pub const CONFIRM: &str = "This pack brings hooks or MCP servers, or its contents could not be read before install. Ask the user, then run attach again with --yes.";
/// Printed after attach and detach.
pub const RELOAD_NOTE: &str = "Restart Claude Code (or reload plugins) so new agents see the change; running agents keep what they loaded.";
/// Printed when the `claude` binary cannot be started.
pub const NOT_FOUND: &str = "claude not found (install Claude Code, or set CLAUDE_BIN)";

/// How long one `claude` call may run.
const CLAUDE_LIMIT: Duration = Duration::from_secs(180);
/// How long to wait for the pipes after the child has gone (a grandchild may hold them open).
const PIPE_GRACE: Duration = Duration::from_secs(1);
/// Names looked at in one folder.
const MAX_SCAN: usize = 200;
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

/// Runs `bin args` in `dir` with the caller's environment and no stdin, killing it at `limit`.
pub fn run_claude(bin: &str, args: &[String], dir: &Path, limit: Duration) -> RunOut {
    let spawned = Command::new(bin)
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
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
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(1),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                break if matches!(other, Ok(None)) { 124 } else { 1 };
            }
        }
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

/// What a pack folder holds, read from files only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub skills: Vec<SkillInfo>,
    pub agents: Vec<String>,
    pub hooks: bool,
    pub mcp_servers: bool,
}

/// At most `max` bytes of a regular file, as text; `None` when it is not a regular file (a pipe
/// would block) or cannot be read.
fn read_prefix(path: &Path, max: u64) -> Option<String> {
    if !fs::metadata(path).ok()?.is_file() {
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

/// The names of a folder, sorted, at most [`MAX_SCAN`] (reading stops at the limit).
fn names_in(dir: &Path) -> Vec<String> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .take(MAX_SCAN)
        .collect();
    names.sort();
    names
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

/// Whether the frontmatter of `text` declares `hooks:`. A frontmatter that does not end inside
/// the text read cannot be checked, so it counts as declaring them.
fn declares_hooks(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return false;
    }
    for line in lines {
        if line.trim_end() == "---" {
            return false;
        }
        if line.starts_with("hooks:") {
            return true;
        }
    }
    true
}

/// The skills under `dir` (one folder each, with a `SKILL.md`) and whether any declares hooks.
fn skills_in(dir: &Path) -> (Vec<SkillInfo>, bool) {
    let (mut skills, mut hooks) = (Vec::new(), false);
    for folder in names_in(dir) {
        let Some(text) = read_prefix(&dir.join(&folder).join("SKILL.md"), MAX_FILE) else {
            continue;
        };
        hooks |= declares_hooks(&text);
        let (info, _) = parse_text_ok(&text, &folder);
        if is_name(&info.name) {
            skills.push(SkillInfo {
                name: info.name,
                description: clean(&info.description),
            });
        }
    }
    (skills, hooks)
}

/// What the pack folder `dir` holds, read as files only: its skills and agents, whether it
/// brings hooks (a `hooks/hooks.json`, a `hooks` key in `.claude-plugin/plugin.json`, or a
/// `hooks:` in the frontmatter of an agent or a skill) and whether it brings MCP servers (a
/// `.mcp.json`, or `mcpServers` in the manifest). A manifest that cannot be parsed is searched
/// as text, and one too long to read whole counts as holding both.
pub fn inspect_dir(dir: &Path) -> Contents {
    let (skills, mut hooks) = skills_in(&dir.join("skills"));
    let mut found = Contents {
        skills,
        ..Contents::default()
    };
    let agents = dir.join("agents");
    for file in names_in(&agents) {
        let Some(stem) = file.strip_suffix(".md") else {
            continue;
        };
        if let Some(text) = read_prefix(&agents.join(&file), MAX_FILE) {
            hooks |= declares_hooks(&text);
        }
        if is_name(stem) {
            found.agents.push(stem.to_string());
        }
    }
    hooks |= dir.join("hooks/hooks.json").is_file();
    let mut mcp = dir.join(".mcp.json").exists();
    let manifest = dir.join(".claude-plugin/plugin.json");
    if fs::metadata(&manifest).is_ok_and(|m| m.len() > MAX_DOC) {
        (hooks, mcp) = (true, true);
    } else if let Some(text) = read_prefix(&manifest, MAX_DOC) {
        match json::loads(&text).ok().and_then(Value::into_object) {
            Some(m) => {
                hooks |= m.contains_key("hooks");
                mcp |= m.contains_key("mcpServers");
            }
            None => {
                hooks |= text.contains("\"hooks\"");
                mcp |= text.contains("\"mcpServers\"");
            }
        }
    }
    found.hooks = hooks;
    found.mcp_servers = mcp;
    found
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
    ]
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
    yes: bool,
    just_me: bool,
}

/// Splits `argv` into words and flags. `--json` is always accepted (it is the only format).
fn parse(argv: &[String], flags: &[&str]) -> Result<Args, Fail> {
    let mut args = Args {
        words: Vec::new(),
        yes: false,
        just_me: false,
    };
    for arg in argv {
        match arg.as_str() {
            "--json" => {}
            "--yes" if flags.contains(&"--yes") => args.yes = true,
            "--just-me" if flags.contains(&"--just-me") => args.just_me = true,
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
    let (own, _) = skills_in(&top.join(".claude/skills"));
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
    contents: Contents,
}

impl Inspected {
    fn id(&self) -> String {
        format!("{}@{}", self.name, self.marketplace)
    }

    fn needs_confirmation(&self) -> bool {
        self.contents.hooks || self.contents.mcp_servers || !self.inspectable
    }

    fn pairs(&self) -> Vec<(&'static str, Value)> {
        let mut pairs = vec![
            ("id", text(&self.id())),
            ("marketplace", text(&self.marketplace)),
            ("inspectable", Value::Bool(self.inspectable)),
        ];
        pairs.extend(contents_pairs(&self.contents));
        pairs.push(("needs_confirmation", Value::Bool(self.needs_confirmation())));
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
        let Some(doc) = read_prefix(&manifest, MAX_MARKET) else {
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
        let plugin = doc
            .get("plugins")
            .and_then(Value::as_array)
            .and_then(|all| {
                all.iter()
                    .filter_map(Value::as_object)
                    .find(|p| p.get("name").and_then(Value::as_str) == Some(name))
            });
        let Some(plugin) = plugin else { continue };
        let dir = match (plugin.get("source"), root) {
            (Some(Value::Str(rel)), Some(root)) => plugin_dir(root, plugin_root.as_deref(), rel),
            _ => None,
        };
        let mut contents = dir.as_deref().map(inspect_dir).unwrap_or_default();
        // a marketplace entry can carry hooks and servers inline, whatever the folder holds
        contents.hooks |= plugin.contains_key("hooks");
        contents.mcp_servers |= plugin.contains_key("mcpServers");
        hits.push(Inspected {
            name: name.to_string(),
            marketplace: market.to_string(),
            inspectable: dir.is_some(),
            contents,
        });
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
    let top = ctx.git_top("attach")?;
    let pack = look_up(ctx, &spec)?;
    if pack.needs_confirmation() && !args.yes {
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
    let c = &pack.contents;
    Ok(object(vec![
        ("attached", text(&id)),
        ("scope", text(scope)),
        ("skills", skills_value(&c.skills)),
        ("hooks", Value::Bool(c.hooks)),
        ("mcp_servers", Value::Bool(c.mcp_servers)),
        ("note", text(RELOAD_NOTE)),
    ]))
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
        "attach" => attach(&ctx, &parse(rest, &["--just-me", "--yes"])?),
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
