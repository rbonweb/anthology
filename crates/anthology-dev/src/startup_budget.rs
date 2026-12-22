//! `anthology-dev startup-budget` (scripts/startup_budget.py). Owner: DV2.
//!
//! Per-agent startup budget: how many bytes each agent reads before it starts work, which is
//! its body, plus every `${CLAUDE_PLUGIN_ROOT}/knowledge/.../SKILL.md` listed under its
//! `## Startup` heading, plus every preloaded `skills:` SKILL.md of anthology-superpowers. A
//! Startup line whose last path is followed by "`, only " is conditional: conditional paths add
//! only the largest one, since a brief needs at most one of them. This module is the single home
//! of that calculation (MT1's test_roster port and DV3's upstream watch call it). Exit codes
//! (GC-5): 0; 1 over or unset; 2 unknown agent (or usage).

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anthology_core::Env;
use anthology_pycompat::argparse::{self, Arg, Nargs};
use anthology_pycompat::pyerr::PyExc;
use regex::Regex;

use crate::Output;
use crate::json_edit::{Uncaught, universal_newlines, utf8_decode_error};
use crate::memory_diff::pystr::splitlines;
use anthology_pycompat::str as pystr;

pub const ANTHOLOGY: &str = "plugins/anthology";
pub const SUPERPOWERS: &str = "plugins/anthology-superpowers";

/// Startup budget in bytes, per agent (plan GC-13, verbatim): the size measured when the roster
/// landed, times 1.15, rounded up. Growth fails the roster test on purpose.
pub const BUDGET: [(&str, u64); 17] = [
    ("researcher", 62694), // raised to ceil(measured * 1.15) = 62694 after the rbonweb/agents port (validation-chain, customer-research and evaluation conditionals; measured 54516; was 59014, measured 51316 after audit B): always + largest conditional (journey-mapping)
    ("architect", 44120), // raised to ceil(measured * 1.15) = 44120 after the rbonweb/agents port (context-engineering 6 and architecture-visualization 11 conditionals; tool-design 20089 bytes is the largest; measured 38365; was 34010 for the case-sensitive tool-name rule, review 2026-12; was lowered to the measured 33865: writing-plans is an on-demand Skill tool line, not a preload (autocompact fix, 2026-12-06); was 45519 for the conditional security-and-hardening (17595 bytes) and three Startup lines (agent-skills vendoring, 2026-12-06); was 27539 (workflow v2 round 1, 2026-12-05); measured 20532, +303 Helpers delegation line (2026-12-05), +126 atl rule, +393 credential path rule (2026-11-28); +551 audit B (2026-12-02); +107 still-running wait line (audit 2 M); +345 skill discovery sentence (2026-12-04); +1295 writing-plans skill preloaded by the architect, -5 "Opus " dropped (net +1290 from 25134; 2026-12-05)
    ("implementer", 42656), // raised to ceil(measured * 1.15) = 42656 after the rbonweb/agents port (flow-test, unhappy-paths and tool-design conditionals; tool-design 20089 bytes is the largest; measured 37092; was 30635 for the case-sensitive tool-name rule, review 2026-12; was raised to the measured 30490 for the write-under-pwd rule (2026-12-07); was lowered to the measured 30176: test-driven-development and verification-before-completion are on-demand Skill tool lines, not preloads (autocompact fix, 2026-12-06); was 43356 for the conditional observability-and-instrumentation (13949 bytes) and its Startup line (agent-skills vendoring, 2026-12-06); was 29272 (workflow v2 round 1, 2026-12-05); measured 23096 (karpathy-guidelines); +303 Helpers delegation line (2026-12-05); 26601 with the Docker cache rule (2026-11-28); +86 US English line (2026-11-28); +551 audit B; +250 still-running wait and no-repo-edit report lines (audit 2 M); +45 report at push (audit 2 N); +345 skill discovery sentence (2026-12-04)
    ("debugger", 41987), // raised to ceil(measured * 1.15) = 41987 after the global execution-defaults preload (measured 36510); was 33293 for the case-sensitive tool-name rule (+145 bytes, review 2026-12); was raised to the measured 33148 for the write-under-pwd rule (+314 bytes, worktree path errors, 2026-12-07); was lowered to the measured 32834: systematic-debugging (9550 bytes) is an on-demand Skill tool line, not a preload (autocompact fix, 2026-12-06); was 42257 for the conditional performance-optimization (16904 bytes) and its Startup line (agent-skills vendoring, 2026-12-06); was 25241, raised to the measured 25241 for the one-container Docker line and the test-scope rule (workflow v2 round 1, 2026-12-05); measured 19275 (karpathy-guidelines), +303 Helpers delegation line (nested Haiku helpers, 2026-12-05), +126 atl rule, +393 credential path rule (owner, 2026-11-28), +88 Docker cache rule (owner, 2026-11-28), +86 US English line (owner, 2026-11-28); +551 audit B; +250 still-running wait and no-repo-edit report lines (audit 2 M); +45 report at push (audit 2 N); +345 skill discovery sentence (attachable skills, 2026-12-04)
    ("reviewer", 45436), // raised to ceil(measured * 1.15) = 45436 after the rbonweb/agents port (ux-review conditional; measured 39509; was 39402 for the case-sensitive tool-name rule, review 2026-12; was measured 39257: always + largest conditional (code-review-and-quality, 21762 bytes; was copy-editing, measured 32641 and budget 37538 in the copy plan 2026-11-28), agent-skills vendoring, 2026-12-06)
    ("scout", 14041), // raised to ceil(measured * 1.15) = 14041 after the global execution-defaults preload (measured 12209); was 9314 for the case-sensitive tool-name rule (+145 bytes, review 2026-12); was raised again to the measured 9169 for the one-container Docker line (workflow v2 round 1, 2026-12-05); measured 5168, +1143 Shell, +71 wait and memory rules, +126 atl, +393 credential path rule (owner, 2026-11-28), +86 US English line (owner, 2026-11-28); +551 audit B; +128 still-running wait line (audit 2 M); raised to the measured 8829 for the slow-command and batched-read Shell rules (workflow v2, 2026-12-05)
    ("docs-writer", 62579), // raised to ceil(measured * 1.15) = 62579 after the global execution-defaults preload (measured 54416); was 51405 for the case-sensitive tool-name rule (+145 bytes, review 2026-12); was raised to the measured 51260 for the write-under-pwd rule (+314 bytes, worktree path errors, 2026-12-07); was measured 50946 (autocompact fix, 2026-12-06): always (15.4 KB) + largest conditional (ux-microcopy, 35577 bytes, vendored, read only for a UX-writing job); was 56465, measured 49100 after audit B (documentation always, the rest on demand; was 102158)
    ("ui-designer", 76060), // raised to ceil(measured * 1.15) = 76060 after the rbonweb/agents port (react-best-practices, frontend-patterns, responsive-design, design-system-capture and superdesign conditionals; measured 66139; was 72886, measured 63379 after audit B): always + largest conditional (ux-microcopy)
    ("ui-reviewer", 88342), // raised to ceil(measured * 1.15) = 88342 after the rbonweb/agents port (design-debt-review and component-library-alignment conditionals; 8649 bytes is the largest; measured 76819; was 67955 for the case-sensitive tool-name rule, review 2026-12; was raised to the measured 67810 for the workflow v2 text and the one-container Docker line (2026-12-05); measured 57379; +303 Helpers delegation line (2026-12-05); +551 audit B; +345 skill discovery sentence (2026-12-04))
    ("product-planner", 67387), // raised to ceil(measured * 1.15) = 67387 after the rbonweb/agents port (requirements, product and validation conditionals; measured 58597; was 63990, measured 55643 after audit B): always + largest conditional (humanizer)
    ("marketer", 76174), // raised to ceil(measured * 1.15) = 76174 after the rbonweb/agents port (marketing, product-experiment and validation conditionals; measured 66238; was 72817, measured 63319 after audit B): always + largest conditional (ai-seo)
    ("blog-writer", 73948), // measured 64302 after audit B (blog-write always; was 96174): always + largest conditional (humanizer)
    ("ops", 15308), // raised to ceil(measured * 1.15) = 15308 after the global execution-defaults preload (measured 13311); was 10708 (measured 9311, caveman only), new agent, audit 2 task N
    ("specialist", 23297), // raised to ceil(measured * 1.15) = 23297 after the global execution-defaults preload (measured 20258); was 16969 for the case-sensitive tool-name rule (+145 bytes, review 2026-12); was raised to the measured 16824 for the write-under-pwd rule (+314 bytes, worktree path errors, 2026-12-07); was lowered to the measured 16510: its two skills are on-demand Skill tool lines, not preloads (autocompact fix, 2026-12-06); was 32619, measured 28364 with the preloads (attachable skills, 2026-12-04)
    ("qa", 38108),         // new agent: ceil(measured 33137 * 1.15)
    ("code-simplifier", 23659), // new agent: ceil(measured 20573 * 1.15)
    ("editor", 77075), // new agent: ceil(measured 67021 * 1.15); humanizer is read on every start
];

/// What follows the closing backtick of the last path on a conditional Startup line.
pub const CONDITIONAL_MARK: &str = "`, only ";

/// One knowledge path of a Startup section, relative to the anthology plugin, and whether its
/// line is conditional.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupFile {
    pub path: String,
    pub conditional: bool,
}

static STARTUP_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\$\{CLAUDE_PLUGIN_ROOT\}/(knowledge/[A-Za-z0-9_./-]+/SKILL\.md)")
        .expect("STARTUP_PATH")
});
static SAFE_AGENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\A[A-Za-z0-9][A-Za-z0-9._-]*\z").expect("SAFE_AGENT_RE"));
static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## (.+)$").expect("HEADING"));

/// An exception the Python does not catch (ruling R10): its class and `str()`.
pub type Error = Uncaught;

/// `suggested_budget`: `ceil(measured * 1.15)` in integer arithmetic.
pub fn suggested_budget(measured: u64) -> u64 {
    (measured * 115).div_ceil(100)
}

/// `sections(body)`: the ordered `## ` heading names, and name → text with `dict(zip(...))`
/// semantics (a repeated name keeps its first position and takes the last text).
pub fn sections(body: &str) -> (Vec<String>, Vec<(String, String)>) {
    let mut names = Vec::new();
    let mut texts = Vec::new();
    let mut last = None;
    for caps in HEADING.captures_iter(body) {
        let whole = caps.get(0).expect("match");
        if let Some(prev) = last.take() {
            texts.push(body[prev..whole.start()].to_string());
        }
        names.push(pystr::strip_ws(&caps[1]).to_string());
        last = Some(whole.end());
    }
    if let Some(prev) = last {
        texts.push(body[prev..].to_string());
    }
    let mut map: Vec<(String, String)> = Vec::new();
    for (name, text) in names.iter().zip(texts) {
        match map.iter_mut().find(|(k, _)| k == name) {
            Some(slot) => slot.1 = text,
            None => map.push((name.clone(), text)),
        }
    }
    (names, map)
}

/// `str(Path(p))`: pathlib's normalized spelling (no `.` parts, no repeated or trailing `/`;
/// exactly two leading slashes are kept; empty is `.`).
pub fn pathlib_str(p: &str) -> String {
    let lead = if p.starts_with("//") && !p.starts_with("///") {
        "//"
    } else if p.starts_with('/') {
        "/"
    } else {
        ""
    };
    let parts: Vec<&str> = p
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    let joined = format!("{lead}{}", parts.join("/"));
    if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// A repository root as the Python sees it: `shown` is `str(Path(root))` (for messages),
/// `fs` the path to open (resolved against the working folder).
#[derive(Clone, Debug)]
pub struct Root {
    pub shown: String,
    pub fs: PathBuf,
}

impl Root {
    /// `root` as given on the command line, opened relative to `cwd`.
    pub fn new(root: &Path, cwd: &Path) -> Root {
        Root {
            shown: pathlib_str(&root.to_string_lossy()),
            fs: cwd.join(root),
        }
    }

    /// `(str(Path(root) / rel), the path to open)`.
    fn join(&self, rel: &str) -> (String, PathBuf) {
        (
            pathlib_str(&format!("{}/{rel}", self.shown)),
            self.fs.join(rel),
        )
    }
}

fn os_error(e: std::io::Error, shown: &str) -> Error {
    let mut exc = PyExc::from(e);
    if let PyExc::OSError { filename, .. } = &mut exc {
        *filename = Some(shown.to_string());
    }
    Uncaught::from_exc(&exc)
}

/// `Path(shown).read_text(encoding="utf-8")`: strict UTF-8, universal newlines.
fn read_text(shown: &str, fs: &Path) -> Result<String, Error> {
    let bytes = std::fs::read(fs).map_err(|e| os_error(e, shown))?;
    if let Some(msg) = utf8_decode_error(&bytes) {
        return Err(Uncaught::new("UnicodeDecodeError", msg));
    }
    let text = String::from_utf8(bytes).expect("checked");
    Ok(universal_newlines(&text))
}

/// `re.match(r"^skills:\s*$", line)`.
fn is_skills_key(line: &str) -> bool {
    line.strip_prefix("skills:")
        .is_some_and(|rest| rest.chars().all(pystr::is_space))
}

/// `re.match(r"^\s+-\s+(\S+)\s*$", line)`: the item.
fn list_item(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(pystr::is_space);
    if rest.len() == line.len() {
        return None;
    }
    let rest = rest.strip_prefix('-')?;
    let token = rest.trim_start_matches(pystr::is_space);
    if token.len() == rest.len() {
        return None;
    }
    let token = token.trim_end_matches(pystr::is_space);
    (!token.is_empty() && !token.chars().any(pystr::is_space)).then_some(token)
}

/// `split_agent(text)` on the decoded text; `shown` names the file in errors.
pub fn split_agent_text(shown: &str, text: &str) -> Result<(Vec<String>, String), Error> {
    let Some(rest) = text.strip_prefix("---\n") else {
        return Err(Uncaught::new(
            "ValueError",
            format!("{shown}: missing frontmatter"),
        ));
    };
    let Some((head, body)) = rest.split_once("\n---") else {
        return Err(Uncaught::new(
            "ValueError",
            format!("{shown}: unterminated frontmatter"),
        ));
    };
    let mut skills = Vec::new();
    let mut in_list = false;
    for line in splitlines(head, false) {
        if is_skills_key(line) {
            in_list = true;
        } else if in_list {
            match list_item(line) {
                Some(item) => skills.push(item.to_string()),
                None => in_list = false,
            }
        }
    }
    Ok((skills, body.trim_start_matches('\n').to_string()))
}

/// `split_agent(path)`: (preloaded skill names, body) of an agent file, without a YAML parser.
pub fn split_agent(path: &Path) -> Result<(Vec<String>, String), Error> {
    let shown = pathlib_str(&path.to_string_lossy());
    let text = read_text(&shown, path)?;
    split_agent_text(&shown, &text)
}

/// `agent_names(root)`: agent file stems, sorted; names that are not plain identifiers are
/// skipped. `Path.glob("*.md")`: every entry (dot names, folders and dangling links too) whose
/// name ends with `.md`, case-sensitively; an unreadable folder gives none.
pub fn agent_names(root: &Root) -> Vec<String> {
    let folder = root.fs.join(ANTHOLOGY).join("agents");
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".md").map(str::to_string))
        .filter(|stem| SAFE_AGENT_RE.is_match(stem))
        .collect();
    names.sort();
    names
}

/// The paths of one Startup line; the line is conditional when the text after its last path
/// starts with [`CONDITIONAL_MARK`].
fn line_entries(line: &str, out: &mut Vec<StartupFile>) {
    let caps: Vec<_> = STARTUP_PATH.captures_iter(line).collect();
    let Some(last) = caps.last() else {
        return;
    };
    let end = last.get(1).expect("group 1").end();
    let conditional = line[end..].starts_with(CONDITIONAL_MARK);
    out.extend(caps.iter().map(|c| StartupFile {
        path: c[1].to_string(),
        conditional,
    }));
}

/// `_parts(root, name)`: (skills, body, startup entries).
fn parts(root: &Root, name: &str) -> Result<(Vec<String>, String, Vec<StartupFile>), Error> {
    let (shown, fs) = root.join(&format!("{ANTHOLOGY}/agents/{name}.md"));
    let text = read_text(&shown, &fs)?;
    let (skills, body) = split_agent_text(&shown, &text)?;
    let (_, map) = sections(&body);
    let startup = map
        .iter()
        .find(|(k, _)| k == "Startup")
        .map_or("", |(_, t)| t.as_str());
    let mut entries = Vec::new();
    for line in startup.split('\n') {
        line_entries(line, &mut entries);
    }
    Ok((skills, body, entries))
}

fn paths(entries: &[StartupFile]) -> Vec<String> {
    entries.iter().map(|e| e.path.clone()).collect()
}

/// `startup_entries(root, name)`: every knowledge file of the Startup section, in order,
/// relative to the anthology plugin, each marked always or conditional.
pub fn startup_entries(root: &Root, name: &str) -> Result<Vec<StartupFile>, Error> {
    Ok(parts(root, name)?.2)
}

/// `startup_files(root, name)`: the knowledge files of the Startup section (always and
/// conditional), relative to the anthology plugin.
pub fn startup_files(root: &Root, name: &str) -> Result<Vec<String>, Error> {
    Ok(paths(&parts(root, name)?.2))
}

/// `always_files(root, name)`: the knowledge files of the Startup section that are read on
/// every start, relative to the anthology plugin.
pub fn always_files(root: &Root, name: &str) -> Result<Vec<String>, Error> {
    let entries = parts(root, name)?.2;
    Ok(entries
        .into_iter()
        .filter(|e| !e.conditional)
        .map(|e| e.path)
        .collect())
}

fn paths_of(skills: &[String], files: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = files.iter().map(|f| format!("{ANTHOLOGY}/{f}")).collect();
    for skill in skills {
        let short = skill.split_once(':').map_or(skill.as_str(), |(_, s)| s);
        paths.push(format!("{SUPERPOWERS}/skills/{short}/SKILL.md"));
    }
    paths
}

/// `startup_paths(root, name)`: every file the agent may read at startup, repo-relative
/// (Startup files, always and conditional, then preloads).
pub fn startup_paths(root: &Root, name: &str) -> Result<Vec<String>, Error> {
    let (skills, _, entries) = parts(root, name)?;
    Ok(paths_of(&skills, &paths(&entries)))
}

/// The size of `rel` (repo-relative), in bytes.
fn file_len(root: &Root, rel: &str) -> Result<u64, Error> {
    let (shown, fs) = root.join(rel);
    Ok(std::fs::metadata(&fs)
        .map_err(|e| os_error(e, &shown))?
        .len())
}

/// `startup_bytes(root, name)`: body + every always Startup file + the largest conditional
/// Startup file (none: 0) + every preloaded SKILL.md, in bytes.
pub fn startup_bytes(root: &Root, name: &str) -> Result<u64, Error> {
    let (skills, body, entries) = parts(root, name)?;
    let mut total = body.len() as u64;
    let mut largest = 0;
    for entry in &entries {
        let len = file_len(root, &format!("{ANTHOLOGY}/{}", entry.path))?;
        if entry.conditional {
            largest = largest.max(len);
        } else {
            total += len;
        }
    }
    for rel in paths_of(&skills, &[]) {
        total += file_len(root, &rel)?;
    }
    Ok(total + largest)
}

/// `agents_reading(root, target)`: agents with a startup file or preload at or under `target`.
pub fn agents_reading(root: &Root, target: &str) -> Result<Vec<String>, Error> {
    let target = target.trim_matches('/');
    if target.is_empty() {
        return Ok(Vec::new());
    }
    let under = format!("{target}/");
    let mut found = Vec::new();
    for name in agent_names(root) {
        if startup_paths(root, &name)?
            .iter()
            .any(|p| p == target || p.starts_with(&under))
        {
            found.push(name);
        }
    }
    Ok(found)
}

/// One `report` record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub agent: String,
    pub measured: u64,
    pub budget: Option<u64>,
}

/// `report(root, names)` against `budget` (the `BUDGET` dict; a parameter so tests replace it).
pub fn report(
    root: &Root,
    names: Option<&[String]>,
    budget: &[(&str, u64)],
) -> Result<Vec<Record>, Error> {
    let all;
    let names = match names {
        Some(n) => n,
        None => {
            all = agent_names(root);
            &all
        }
    };
    names
        .iter()
        .map(|n| {
            Ok(Record {
                agent: n.clone(),
                measured: startup_bytes(root, n)?,
                budget: budget.iter().find(|(k, _)| k == n).map(|&(_, v)| v),
            })
        })
        .collect()
}

/// The checkout this binary was built from (the Python's `__file__`-relative default root).
pub fn default_root() -> PathBuf {
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::canonicalize(&built).unwrap_or(built)
}

/// `main`'s `ArgumentParser` (`prog` is the script's name, as `sys.argv[0]` gives it).
/// `COLUMNS` sets the help width, as `shutil.get_terminal_size` reads it.
fn spec(env: &Env) -> argparse::Spec {
    argparse::Spec::new("startup_budget.py")
        .description("Print each agent's startup size against its budget.")
        .width(argparse::help_width(env.get("COLUMNS"), None))
        .arg(
            Arg::positional("agents")
                .nargs(Nargs::ZeroOrMore)
                .help("agent names (default: all)"),
        )
        .arg(Arg::option(&["--root"]).help("repository root (default: this checkout)"))
}

/// Runs `anthology-dev startup-budget …`; `args` are the arguments after `startup-budget`.
pub fn run(args: &[OsString], stdin: &mut dyn Read) -> Output {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    run_in(args, stdin, &Env::from_process(), &cwd)
}

/// `startup_budget.main(args)` in `cwd`, with the real `BUDGET`.
pub fn run_in(args: &[OsString], stdin: &mut dyn Read, env: &Env, cwd: &Path) -> Output {
    let _ = stdin;
    main_with(args, env, cwd, &BUDGET)
}

/// `main(argv)` with `budget` in place of `BUDGET` (the `mock.patch.dict` seam).
pub fn main_with(args: &[OsString], env: &Env, cwd: &Path, budget: &[(&str, u64)]) -> Output {
    let parsed = match argparse::parse(&spec(env), args) {
        Ok(p) => p,
        Err(e) => {
            return Output {
                stdout: e.stdout.into_bytes(),
                stderr: e.stderr.into_bytes(),
                code: e.code,
            };
        }
    };
    let root = match parsed.os_str("root") {
        Some(r) => Root::new(Path::new(r), cwd),
        None => Root::new(&default_root(), cwd),
    };
    let agents: Vec<String> = parsed
        .list("agents")
        .iter()
        .map(|a| {
            a.as_os_str()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
        })
        .collect();
    let known = agent_names(&root);
    let unknown: Vec<&str> = agents
        .iter()
        .filter(|a| !known.contains(a))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Output {
            stdout: format!(
                "unknown agent(s): {}; known: {}\n",
                unknown.join(", "),
                known.join(", ")
            )
            .into_bytes(),
            code: 2,
            ..Output::default()
        };
    }
    let names = (!agents.is_empty()).then_some(agents.as_slice());
    let records = match report(&root, names, budget) {
        Ok(r) => r,
        Err(e) => return e.into_output("startup-budget", Vec::new()),
    };
    let mut out = String::new();
    let mut bad = 0;
    for rec in records {
        let status = match rec.budget {
            None => {
                bad += 1;
                "no budget set".to_string()
            }
            Some(b) if rec.measured > b => {
                bad += 1;
                format!(
                    "OVER; if intended set BUDGET to {}",
                    suggested_budget(rec.measured)
                )
            }
            Some(_) => "ok".to_string(),
        };
        let budget = rec.budget.map_or("None".to_string(), |b| b.to_string());
        out.push_str(&format!(
            "{}: {} bytes of {budget} budget ({status})\n",
            rec.agent, rec.measured
        ));
    }
    Output {
        stdout: out.into_bytes(),
        stderr: Vec::new(),
        code: i32::from(bad > 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pathlib_spelling() {
        assert_eq!(pathlib_str(""), ".");
        assert_eq!(pathlib_str("./a//b/./c/"), "a/b/c");
        assert_eq!(pathlib_str("//x/y"), "//x/y");
        assert_eq!(pathlib_str("///x"), "/x");
        assert_eq!(pathlib_str("a/../b"), "a/../b");
    }

    #[test]
    fn sections_follow_re_split_and_dict_zip() {
        let (names, map) = sections("intro\n## A \nx\n## B\ny\n## A\nz");
        assert_eq!(names, ["A", "B", "A"]);
        assert_eq!(
            map,
            [
                ("A".to_string(), "\nz".to_string()),
                ("B".to_string(), "\ny\n".to_string())
            ]
        );
    }

    #[test]
    fn frontmatter_list_lines() {
        assert!(is_skills_key("skills:") && is_skills_key("skills:\u{a0} "));
        assert!(!is_skills_key("skills: x") && !is_skills_key(" skills:"));
        assert_eq!(list_item("  - a:b "), Some("a:b"));
        assert_eq!(list_item("- a"), None);
        assert_eq!(list_item("  -a"), None);
        assert_eq!(list_item("  - a b"), None);
        assert_eq!(list_item("\u{3000}-\u{85}x"), Some("x"));
    }
}
