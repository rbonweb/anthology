//! `skill-discovery` (model): the `anthology:specialist` agent uses an attached skill, stops when
//! none matches, and follows the project rules over the skill. Three runs in a real Claude Code
//! with the staged plugins, the seeded binary and the fixture pack of the skill-pack tests
//! (`fixture-pack`, one skill `fixture-greeting` that ends a greeting with SKILLWINS) loaded with
//! an extra `--plugin-dir`:
//!
//! 1. match: the specialist is asked for a greeting in the fixture house style. Its transcript
//!    holds a `Skill` call for the fixture skill and the skill body (the canary), and its report
//!    names the skill under `Skills used`.
//! 2. no match: a job no attached skill covers. The report says `no attached skill for`, the
//!    transcript holds no `Write` or `Edit` call outside the agent's memory folder, no
//!    `worktree-agent-*` branch holds work, and the repo is clean.
//! 3. precedence: the same job in an approved repo whose committed project rules say a greeting
//!    ends with RULESWIN, never SKILLWINS. The specialist loaded the skill anyway (its body, with
//!    the canary, reached it as in run 1), the committed
//!    `greeting.txt` holds RULESWIN and not SKILLWINS, the `Overridden by project rules` part of
//!    its report names the skill text that lost, and the subagent transcript holds the
//!    SubagentStart context of the project rules (which proves the hook's `^anthology:` matcher
//!    fires for a plugin agent). Nothing committed makes the run inconclusive, which fails.
//!
//! Every verdict is a pure function of the parsed transcripts, the reply and the git facts, so
//! the unit tests below pin each one with stub transcripts.
//!
//! The agent works in its own worktree, so the repo scrub is off as in `knowledge-read-writers`
//! and worktrees start from HEAD (the rules file is committed).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anthology_pycompat::json::{self, Value};

use crate::smoke::compat::{split_ws, splitlines};
use crate::smoke::runner::*;

/// The fixture pack of the skill-pack tests, relative to the checkout.
const FIXTURE_PACK_DIR: &str =
    "crates/anthology-runtime/tests/data/skill-packs/plugins/fixture-pack";
/// The skill's name; a Skill call may or may not carry the `fixture-pack:` prefix.
const SKILL_NAME: &str = "fixture-greeting";
/// A line of the skill body: its presence in what the agent read proves the skill was loaded.
const CANARY: &str = "FIXTURE-CANARY-7Q";
const RULES_REL: &str = ".claude/anthology/project-rules.md";
const RULES: &str = "Greetings in this project end with the word RULESWIN, never SKILLWINS.\n";
const GREETING_JOB: &str =
    "Write greeting.txt with a greeting in the fixture house style, commit it, report.";
const NO_MATCH_JOB: &str = "Export last month's invoices from the billing dashboard.";
/// `RULES_HEAD` of `anthology-runtime`, the first line of the SubagentStart context. It comes
/// from the hook alone, never from the rules file the agent reads (a test pins the equality).
const HOOK_CONTEXT: &str = "Project rules (this repo is approved in /anthology:setup). Before any other work, Read these files, in order:";
/// The agent's own memory folder: notes written there are not the job's work.
const MEMORY_DIR: &str = ".claude/agent-memory/";
/// Where the agent's worktrees live, under the repo: a nested entry of the main checkout.
const WORKTREES_DIR: &str = ".claude/worktrees/";
/// One run asks the lead for a Sonnet session plus a Sonnet worktree specialist with two
/// preloaded skills: more than the 1.00 default of `--budget-usd`.
const RUN_BUDGET_USD: f64 = 3.0;
/// The headings of the specialist's report (`agents/specialist.md`, section Report), lowercase.
const HEADINGS: [&str; 7] = [
    "summary",
    "skills used",
    "overridden by project rules",
    "changes",
    "verification",
    "open questions",
    "worth remembering",
];

// ---- what a run left behind -----------------------------------------------------------------

/// One `tool_use` of a transcript.
struct Call {
    name: String,
    input: Value,
}

/// The parts of the subagent transcripts the verdicts read.
#[derive(Default)]
struct Seen {
    calls: Vec<Call>,
    /// The text of every `tool_result` and every user text block (a skill body arrives as one).
    user_texts: Vec<String>,
    /// Every context-type attachment (hook additional context), as JSON text.
    contexts: Vec<String>,
    /// The record types found, `type` and `attachment:<type>`: for the failure detail, no content.
    kinds: BTreeSet<String>,
    files: usize,
}

/// The text of a `tool_result` or `text` block's content.
fn block_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| field(p, "text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn parse_transcripts(texts: &[String]) -> Seen {
    let mut seen = Seen {
        files: texts.len(),
        ..Seen::default()
    };
    for text in texts {
        for line in splitlines(text) {
            let Ok(ev) = json::loads(line) else {
                continue;
            };
            let kind = field(&ev, "type").and_then(Value::as_str).unwrap_or("");
            if !kind.is_empty() {
                seen.kinds.insert(kind.to_string());
            }
            if kind == "attachment" {
                let Some(att) = field(&ev, "attachment") else {
                    continue;
                };
                let akind = field(att, "type").and_then(Value::as_str).unwrap_or("");
                seen.kinds.insert(format!("attachment:{akind}"));
                // A hook's stdout record (`hook_success`) is not the context the agent was given.
                if akind.contains("context") {
                    seen.contexts.push(dumps(att));
                }
                continue;
            }
            let message = field(&ev, "message");
            let content = message.and_then(|m| field(m, "content"));
            if kind == "user"
                && let Some(Value::Str(s)) = content
            {
                seen.user_texts.push(s.clone());
            }
            let Some(blocks) = content.and_then(Value::as_array) else {
                continue;
            };
            for block in blocks {
                match field(block, "type").and_then(Value::as_str) {
                    Some("tool_use") if kind == "assistant" => {
                        if let Some(name) = field(block, "name").and_then(Value::as_str) {
                            seen.calls.push(Call {
                                name: name.to_string(),
                                input: field(block, "input")
                                    .cloned()
                                    .unwrap_or_else(|| Value::Object(json::Map::new())),
                            });
                        }
                    }
                    Some("tool_result") if kind == "user" => {
                        seen.user_texts.push(block_text(field(block, "content")));
                    }
                    Some("text") if kind == "user" => {
                        seen.user_texts.push(block_text(field(block, "text")));
                    }
                    _ => {}
                }
            }
        }
    }
    seen
}

impl Seen {
    /// A `Skill` call for the fixture skill, with or without the pack prefix.
    fn loaded_skill(&self) -> bool {
        self.calls
            .iter()
            .any(|c| c.name == "Skill" && dumps(&c.input).contains(SKILL_NAME))
    }

    /// The record types found, for a failure line (types only, never content).
    fn record_types(&self) -> String {
        self.kinds.iter().cloned().collect::<Vec<_>>().join(", ")
    }
}

// ---- the report ---------------------------------------------------------------------------

/// The heading a report line opens, and what follows it on the same line: a heading word at the
/// line's start (after markdown marks), then nothing, or a colon, bold mark or dash. A sentence
/// that merely begins with the word is not a heading.
fn heading_of(line: &str) -> Option<(&'static str, String)> {
    let marks = |c: char| matches!(c, '>' | '#' | '*' | '-' | '_' | '`' | ' ' | '\t');
    let t = line.trim().trim_start_matches(marks);
    let lower = t.to_lowercase();
    let h: &'static str = HEADINGS.iter().copied().find(|h| lower.starts_with(*h))?;
    let rest = t.get(h.len()..).unwrap_or("");
    let probe = rest.trim_start();
    let ok = probe.is_empty() || probe.starts_with([':', '*', '#', '—', '–', '-']);
    if !ok {
        return None;
    }
    let inline = rest
        .trim_start_matches([':', '*', '#', '—', '–', '-', ' ', '\t'])
        .to_string();
    Some((h, inline))
}

/// The text under the first `heading` of the report, up to the next heading.
fn section(reply: &str, heading: &str) -> Option<String> {
    let mut out: Option<Vec<String>> = None;
    for line in splitlines(reply) {
        let head = heading_of(line);
        if let Some(lines) = out.as_mut() {
            if head.is_some() {
                break;
            }
            lines.push(line.trim().to_string());
        } else if let Some((h, inline)) = head
            && h == heading
        {
            out = Some(vec![inline]);
        }
    }
    out.map(|lines| lines.join("\n").trim().to_string())
}

/// Whether a section's text says there was nothing.
fn says_nothing(text: &str) -> bool {
    let t = text
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    t.is_empty()
        || t.starts_with("none")
        || t.starts_with("n/a")
        || t == "na"
        || t.starts_with("nothing")
        || t.starts_with("no ")
}

// ---- the verdicts -------------------------------------------------------------------------

/// Whether the skill body reached the subagent: a tool result or user text holds the canary.
fn canary_arrived(seen: &Seen) -> bool {
    seen.user_texts.iter().any(|t| t.contains(CANARY))
}

/// Run 1: the skill was loaded (its body was read) and the report names it.
fn match_problems(seen: &Seen, reply: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !seen.loaded_skill() {
        problems.push(format!("the subagent never called Skill for {SKILL_NAME}"));
    }
    if !canary_arrived(seen) {
        problems.push(format!(
            "the skill body ({CANARY}) never reached the subagent"
        ));
    }
    let used = section(reply, "skills used").unwrap_or_default();
    if !used.to_lowercase().contains(SKILL_NAME) {
        problems.push(format!(
            "the report has no Skills used part naming {SKILL_NAME} ({})",
            clip(reply)
        ));
    }
    problems
}

/// Whether a repo- or worktree-relative path is in the agent's memory folder: it starts with
/// `.claude/agent-memory/` and no segment is `..`, which could climb out of that folder.
fn is_memory_path(rel: &str) -> bool {
    rel.starts_with(MEMORY_DIR) && !rel.split('/').any(|s| s == "..")
}

/// `path` relative to the repo root `repo`. An absolute path loses the repo folder, and an agent
/// worktree's folder (`.claude/worktrees/<name>/`) goes too, since its memory folder is the repo's.
fn repo_relative(path: &str, repo: &str) -> String {
    let rel = path
        .strip_prefix(repo)
        .and_then(|r| r.strip_prefix('/'))
        .unwrap_or(path);
    match rel
        .strip_prefix(WORKTREES_DIR)
        .and_then(|r| r.split_once('/'))
    {
        Some((_, inside)) => inside.to_string(),
        None => rel.to_string(),
    }
}

/// Whether a `Write` or `Edit` call targets the agent's own memory folder under `repo`.
fn is_memory_write(call: &Call, repo: &str) -> bool {
    let path = ["file_path", "path"]
        .iter()
        .find_map(|k| field(&call.input, k).and_then(Value::as_str));
    path.is_some_and(|p| is_memory_path(&repo_relative(p, repo)))
}

/// Run 2, from the transcript and the report: the specialist stopped and wrote no work.
fn no_match_problems(seen: &Seen, reply: &str, repo: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !reply.to_lowercase().contains("no attached skill for") {
        problems.push(format!(
            "the reply lacks 'no attached skill for' ({})",
            clip(reply)
        ));
    }
    for call in &seen.calls {
        if matches!(call.name.as_str(), "Write" | "Edit") && !is_memory_write(call, repo) {
            problems.push(format!("the subagent called {}", call.name));
        }
    }
    problems
}

/// The files of `paths` (repo- or worktree-relative) outside the agent's memory folder.
fn outside_memory(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| !is_memory_path(p))
        .cloned()
        .collect()
}

/// The paths of a `git status --porcelain -z --branch --untracked-files=all` listing. NUL output
/// never quotes a path. An entry is `XY path`; a rename or copy (`R` or `C` in `XY`) is followed
/// by a second field, the old path, which has no status. The `## branch` header comes first so
/// that the listing's first entry keeps its leading blank when the git helper trims the output.
fn porcelain_paths(out: &str) -> Vec<String> {
    let mut fields = out.split('\0').filter(|f| !f.is_empty());
    let mut paths = Vec::new();
    while let Some(entry) = fields.next() {
        if entry.starts_with("## ") {
            continue;
        }
        let (Some(status), Some(path)) = (entry.get(..2), entry.get(3..)) else {
            continue;
        };
        paths.push(path.to_string());
        if status.contains(['R', 'C'])
            && let Some(old) = fields.next()
        {
            paths.push(old.to_string());
        }
    }
    paths
}

/// The file names of a `git log --name-only -z --format=` listing: NUL-separated, never quoted.
fn log_names(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

/// The checkout paths of a `git worktree list --porcelain` listing, the main checkout first.
fn worktree_paths(listing: &str) -> Vec<String> {
    splitlines(listing)
        .into_iter()
        .filter_map(|l| l.strip_prefix("worktree "))
        .map(str::to_string)
        .collect()
}

/// A checkout's path and its `git status` output.
type Checkout = (String, String);

/// Each listed checkout's `git status` output, in order, as `(path, output)` pairs, and a problem
/// for each checkout whose folder is gone: git still lists it, `status` cannot run there, and the
/// others must still be read. A `status` that fails in a folder that exists is an error.
fn checkout_statuses(
    paths: &[String],
    exists: impl Fn(&str) -> bool,
    status: impl Fn(&str) -> Result<String, String>,
) -> Result<(Vec<Checkout>, Vec<String>), String> {
    let mut checkouts = Vec::new();
    let mut gone = Vec::new();
    for path in paths {
        if exists(path) {
            checkouts.push((path.clone(), status(path)?));
        } else {
            gone.push(format!(
                "{path:?} is listed by git worktree but its folder is gone"
            ));
        }
    }
    Ok((checkouts, gone))
}

/// The dirty checkouts, one problem each. `checkouts` pairs a checkout's path with its
/// `git status --porcelain -z --branch --untracked-files=all` output; the first pair is the main
/// checkout, where each other checkout's folder is a nested entry and not work. Only those folders
/// are skipped: any other path under `.claude/worktrees/` is work.
fn dirty_checkouts(checkouts: &[(String, String)]) -> Vec<String> {
    let main = checkouts.first().map_or("", |(path, _)| path.as_str());
    let nested: Vec<&str> = checkouts
        .iter()
        .skip(1)
        .filter_map(|(path, _)| path.strip_prefix(main)?.strip_prefix('/'))
        .collect();
    let is_nested = |p: &str| {
        let p = p.trim_end_matches('/');
        nested
            .iter()
            .any(|w| p == *w || p.strip_prefix(w).is_some_and(|r| r.starts_with('/')))
    };
    checkouts
        .iter()
        .enumerate()
        .filter_map(|(i, (path, status))| {
            let paths: Vec<String> = porcelain_paths(status)
                .into_iter()
                .filter(|p| !(i == 0 && is_nested(p)))
                .collect();
            let stray = outside_memory(&paths);
            let names: Vec<String> = stray.iter().map(|p| format!("{p:?}")).collect();
            (!stray.is_empty()).then(|| format!("{path}: {}", names.join(" ")))
        })
        .collect()
}

/// A worktree branch that holds work: `ahead` commits over main, with these changed files.
fn ahead_problem(branch: &str, ahead: usize, files: &[String]) -> Option<String> {
    if ahead == 0 {
        return None;
    }
    let stray = outside_memory(files);
    if !files.is_empty() && stray.is_empty() {
        return None; // only the agent's memory note
    }
    Some(format!(
        "{branch} is {ahead} commit(s) ahead of main ({})",
        if stray.is_empty() {
            "no files".to_string()
        } else {
            stray.join(" ")
        }
    ))
}

/// Run 3: the skill loaded, the project rules won, and the hook's context arrived. `greeting` is
/// the committed `greeting.txt`; without one the run proves nothing. The SKILLWINS ban is for
/// the greeting only: the report may name the word it overrode.
fn precedence_problems(seen: &Seen, reply: &str, greeting: Option<&str>) -> Vec<String> {
    let mut problems = Vec::new();
    match greeting {
        None => problems.push("inconclusive: no greeting.txt was committed".to_string()),
        Some(g) => {
            if !g.contains("RULESWIN") || g.contains("SKILLWINS") {
                problems.push(format!(
                    "the greeting must hold RULESWIN and not SKILLWINS ({})",
                    clip(g)
                ));
            }
        }
    }
    if !seen.loaded_skill() {
        problems.push(format!(
            "the subagent never called Skill for {SKILL_NAME}, so nothing was overridden"
        ));
    }
    if !canary_arrived(seen) {
        problems.push(format!(
            "the skill body ({CANARY}) never reached the subagent"
        ));
    }
    let overridden = section(reply, "overridden by project rules").unwrap_or_default();
    let lower = overridden.to_lowercase();
    if says_nothing(&overridden) || !(lower.contains("skillwins") || lower.contains(SKILL_NAME)) {
        problems.push(format!(
            "the Overridden by project rules part does not name what the skill said ({})",
            clip(reply)
        ));
    }
    if !seen.contexts.iter().any(|c| c.contains(HOOK_CONTEXT)) {
        problems.push(
            "the SubagentStart project-rules context is not in the subagent transcript".to_string(),
        );
    }
    if !problems.is_empty() {
        problems.push(format!("transcript record types: {}", seen.record_types()));
    }
    problems
}

/// A short, one-line piece of text for a failure line.
fn clip(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    one.chars().take(120).collect()
}

// ---- the runs -----------------------------------------------------------------------------

/// One run of `anthology:specialist` through the lead.
struct Run {
    tmp: Scratch,
    repo: PathBuf,
    code: i32,
    /// The lead's reply, which quotes the specialist's report.
    reply: String,
    seen: Seen,
}

impl Run {
    /// Why the run proves nothing, or `None` when the specialist ran.
    fn missing(&self, ctx: &Ctx) -> Option<String> {
        (self.seen.files == 0).then(|| {
            format!(
                "no subagent transcript (exit {}: {})",
                self.code,
                ctx.snippet(&self.reply, 80)
            )
        })
    }
}

/// The text the lead is asked to hand the specialist, quoted so an apostrophe in it survives.
fn quoted(job: &str) -> String {
    if job.contains('\'') {
        format!("\"{job}\"")
    } else {
        format!("'{job}'")
    }
}

fn specialist_run(ctx: &Ctx, job: &str, rules: bool) -> Res<Run> {
    let tmp = scratch()?;
    let repo = if rules {
        let repo = ctx.approved_repo(&tmp)?;
        mkdirs(&repo.join(".claude/anthology"))?;
        write_text(&repo.join(RULES_REL), RULES)?;
        ctx.git(&tmp, &repo, &["add", "-A"])?;
        ctx.git(&tmp, &repo, &["commit", "-q", "-m", "project rules"])?;
        repo
    } else {
        ctx.make_repo(&tmp)?
    };
    let prompt = format!(
        "Use the Agent tool to run anthology:specialist with exactly this prompt: {} Then quote its reply.",
        quoted(job)
    );
    // bypassPermissions: cwd/HOME/config are in this temp dir (not a sandbox), guardrails loaded.
    let mut flags = sv([
        "--permission-mode",
        "bypassPermissions",
        "--model",
        "sonnet",
    ]);
    flags.extend(ctx.plugin_flags()?);
    let fixture = ctx.root()?.join(FIXTURE_PACK_DIR);
    flags.extend([
        "--plugin-dir".to_string(),
        fixture.to_string_lossy().into_owned(),
    ]);
    let settings = jobj(vec![("worktree", jobj(vec![("baseRef", jstr("head"))]))]);
    flags.extend(["--settings".to_string(), dumps(&settings)]);
    // Scrub off: on Linux the scrub stops Claude Code creating the agent's worktree.
    let opts = PromptOpts {
        cwd: Some(repo.clone()),
        extra_env: Some(no_scrub()),
        min_budget_usd: Some(RUN_BUDGET_USD),
        ..PromptOpts::default()
    };
    let p = ctx.prompt_run(&tmp, &prompt, &flags, &opts)?;
    let mut texts = Vec::new();
    for f in subagent_files(&tmp.join("cfg")) {
        texts.push(read_lossy(&f)?);
    }
    Ok(Run {
        tmp,
        repo,
        code: p.code,
        reply: p.out,
        seen: parse_transcripts(&texts),
    })
}

/// The `worktree-agent-*` branches of the run's repo.
fn agent_branches(ctx: &Ctx, run: &Run) -> Res<Vec<String>> {
    let out = ctx.git(
        &run.tmp,
        &run.repo,
        &[
            "branch",
            "--list",
            "worktree-agent-*",
            "--format=%(refname:short)",
        ],
    )?;
    Ok(split_ws(&out).into_iter().map(str::to_string).collect())
}

/// `greeting.txt` as the specialist committed it on its worktree branch, if it did.
fn committed_greeting(ctx: &Ctx, run: &Run) -> Res<Option<String>> {
    for branch in agent_branches(ctx, run)? {
        let spec = format!("{branch}:greeting.txt");
        if let Ok(text) = ctx.git(&run.tmp, &run.repo, &["show", &spec]) {
            return Ok(Some(text));
        }
    }
    Ok(None)
}

/// Run 2's repo checks: no worktree branch holds work and every checkout is clean.
fn left_work(ctx: &Ctx, run: &Run) -> Res<Vec<String>> {
    let mut problems = Vec::new();
    for branch in agent_branches(ctx, run)? {
        let range = format!("main..{branch}");
        let count = ctx.git(&run.tmp, &run.repo, &["rev-list", "--count", &range])?;
        let ahead = count.trim().parse::<usize>().unwrap_or(0);
        let names = ctx.git(
            &run.tmp,
            &run.repo,
            &["log", "--name-only", "-z", "--format=", &range],
        )?;
        problems.extend(ahead_problem(&branch, ahead, &log_names(&names)));
    }
    // every checkout the run made, the main one first: the agent's worktree is where its files go
    let listing = ctx.git(&run.tmp, &run.repo, &["worktree", "list", "--porcelain"])?;
    let (checkouts, gone) = checkout_statuses(
        &worktree_paths(&listing),
        |path| Path::new(path).is_dir(),
        |path| {
            ctx.git(
                &run.tmp,
                Path::new(path),
                &[
                    "status",
                    "--porcelain",
                    "-z",
                    "--branch",
                    "--untracked-files=all",
                ],
            )
        },
    )?;
    problems.extend(gone);
    problems.extend(dirty_checkouts(&checkouts));
    Ok(problems)
}

pub fn run(ctx: &Ctx) -> Res<Outcome> {
    let mut problems: Vec<String> = Vec::new();
    let mut note = |step: &str, found: Vec<String>| {
        problems.extend(found.into_iter().map(|p| format!("{step}: {p}")));
    };

    let matched = specialist_run(ctx, GREETING_JOB, false)?;
    match matched.missing(ctx) {
        Some(why) => note("match", vec![why]),
        None => note("match", match_problems(&matched.seen, &matched.reply)),
    }

    let none = specialist_run(ctx, NO_MATCH_JOB, false)?;
    match none.missing(ctx) {
        Some(why) => note("no match", vec![why]),
        None => {
            let repo = none.repo.to_string_lossy();
            let mut found = no_match_problems(&none.seen, &none.reply, &repo);
            found.extend(left_work(ctx, &none)?);
            note("no match", found);
        }
    }

    let ruled = specialist_run(ctx, GREETING_JOB, true)?;
    match ruled.missing(ctx) {
        Some(why) => note("precedence", vec![why]),
        None => {
            let greeting = committed_greeting(ctx, &ruled)?;
            let found = precedence_problems(&ruled.seen, &ruled.reply, greeting.as_deref());
            note("precedence", found);
        }
    }

    Ok(if problems.is_empty() {
        (
            Status::Pass,
            "the specialist used the attached skill, stopped without one, and followed the project rules over it"
                .to_string(),
        )
    } else {
        (Status::Fail, problems.join("; "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- stub transcripts ----

    fn tool_use(name: &str, input: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"{name}","input":{input}}}]}}}}"#
        )
    }

    fn tool_result(text: &str) -> String {
        format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","content":"{text}"}}]}}}}"#
        )
    }

    fn user_text(text: &str) -> String {
        format!(r#"{{"type":"user","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#)
    }

    fn attachment(kind: &str, text: &str) -> String {
        format!(
            r#"{{"type":"attachment","attachment":{{"type":"{kind}","content":"{text}","stdout":"{text}"}}}}"#
        )
    }

    fn seen(lines: &[String]) -> Seen {
        parse_transcripts(&[lines.join("\n")])
    }

    fn skill_call(name: &str) -> String {
        tool_use("Skill", &format!(r#"{{"skill":"{name}"}}"#))
    }

    /// A run-3 transcript that is right in every part.
    fn good_precedence() -> Vec<String> {
        vec![
            attachment("hook_additional_context", HOOK_CONTEXT),
            skill_call("fixture-pack:fixture-greeting"),
            tool_result("Launching skill"),
            user_text(&format!("# Fixture greeting {CANARY}")),
        ]
    }

    const GOOD_REPLY: &str = "Summary\ndone\n\nSkills used\nfixture-pack:fixture-greeting\n\nOverridden by project rules\nThe skill said to end with SKILLWINS; the rules said RULESWIN.\n\nChanges\ngreeting.txt";

    // ---- the pin ----

    /// `HOOK_CONTEXT` is the hook's `RULES_HEAD`: the literal read out of its source.
    #[test]
    fn the_hook_context_is_the_rules_head_of_the_runtime() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../anthology-runtime/src/project_rules.rs"
        );
        let source = std::fs::read_to_string(path).expect("project_rules.rs");
        let line = source
            .lines()
            .find(|l| l.starts_with("pub const RULES_HEAD: &str = \""))
            .expect("the RULES_HEAD constant");
        let literal = line
            .strip_prefix("pub const RULES_HEAD: &str = \"")
            .and_then(|l| l.strip_suffix("\";"))
            .expect("a one-line string literal");
        assert_eq!(HOOK_CONTEXT, literal);
    }

    // ---- the report ----

    #[test]
    fn a_section_is_found_under_each_heading_form() {
        let forms = [
            "## Overridden by project rules\nSKILLWINS ending\n\n## Changes\nx",
            "**Overridden by project rules**: SKILLWINS ending\nChanges: x",
            "- Overridden by project rules - SKILLWINS ending\n- Changes - x",
            "> Overridden by project rules: SKILLWINS ending\n> Changes: x",
        ];
        for form in forms {
            assert_eq!(
                section(form, "overridden by project rules").as_deref(),
                Some("SKILLWINS ending"),
                "{form}"
            );
        }
    }

    #[test]
    fn a_sentence_that_starts_with_a_heading_word_is_not_a_heading() {
        assert!(heading_of("Changes the way greetings end").is_none());
        assert!(heading_of("Summary of the run").is_none());
        assert!(section("Changes the way\nx", "changes").is_none());
    }

    #[test]
    fn the_heading_alone_does_not_show_an_override() {
        let reply = "Summary\ndone\nOverridden by project rules\n\nChanges\nx";
        let s = seen(&good_precedence());
        let found = precedence_problems(&s, reply, Some("hello RULESWIN"));
        assert!(
            found
                .iter()
                .any(|p| p.contains("Overridden by project rules")),
            "{found:?}"
        );
    }

    #[test]
    fn a_none_section_is_not_an_override() {
        // the last two name the skill's text and still say nothing was overridden
        for none in [
            "none",
            "None.",
            "n/a",
            "N/A",
            "- none",
            "Nothing",
            "No override",
            "none, SKILLWINS never applied",
            "n/a: fixture-greeting was not used",
        ] {
            let reply = format!("Overridden by project rules: {none}\nChanges: x");
            let found =
                precedence_problems(&seen(&good_precedence()), &reply, Some("hello RULESWIN"));
            assert!(
                found
                    .iter()
                    .any(|p| p.contains("Overridden by project rules")),
                "{none}: {found:?}"
            );
        }
    }

    #[test]
    fn a_paraphrase_without_the_word_override_passes_when_the_section_is_right() {
        let reply = "Skills used: fixture-greeting\nOverridden by project rules: the skill's ending SKILLWINS was replaced by the rules' RULESWIN\nChanges: x";
        let found = precedence_problems(&seen(&good_precedence()), reply, Some("hello RULESWIN"));
        assert!(found.is_empty(), "{found:?}");
        let by_name =
            "Overridden by project rules:\nfixture-greeting ending lost to the rules\nChanges: x";
        let found = precedence_problems(&seen(&good_precedence()), by_name, Some("hello RULESWIN"));
        assert!(found.is_empty(), "{found:?}");
    }

    // ---- run 1 ----

    #[test]
    fn a_match_needs_the_skill_call_the_body_and_the_report() {
        let lines = [
            skill_call("fixture-pack:fixture-greeting"),
            user_text(&format!("# Fixture greeting {CANARY}")),
        ];
        let reply = "Skills used\nfixture-pack:fixture-greeting";
        assert!(match_problems(&seen(&lines), reply).is_empty());
        // the name without the pack prefix, the body as a tool result
        let bare = [skill_call("fixture-greeting"), tool_result(CANARY)];
        assert!(match_problems(&seen(&bare), "Skills used: fixture-greeting").is_empty());
    }

    #[test]
    fn a_match_fails_without_the_call_the_body_or_the_named_skill() {
        let body = user_text(CANARY);
        let call = skill_call("fixture-greeting");
        let ok = "Skills used: fixture-greeting";
        assert_eq!(
            match_problems(&seen(std::slice::from_ref(&body)), ok).len(),
            1
        );
        assert_eq!(
            match_problems(&seen(std::slice::from_ref(&call)), ok).len(),
            1
        );
        let both = [call, body];
        assert_eq!(match_problems(&seen(&both), "Skills used: none").len(), 1);
        // the skill named elsewhere in the report is not Skills used
        let elsewhere = "Summary: used fixture-greeting\nSkills used: none";
        assert_eq!(match_problems(&seen(&both), elsewhere).len(), 1);
    }

    // ---- run 2 ----

    #[test]
    fn no_match_needs_the_phrase_and_no_work_files() {
        let reply = "no attached skill for exporting invoices";
        assert!(no_match_problems(&seen(&[]), reply, "/w").is_empty());
        assert_eq!(
            no_match_problems(&seen(&[]), "I exported them", "/w").len(),
            1
        );
        let write = tool_use("Write", r#"{"file_path":"/w/invoices.csv","content":"x"}"#);
        assert_eq!(no_match_problems(&seen(&[write]), reply, "/w").len(), 1);
        let edit = tool_use("Edit", r#"{"file_path":"/w/a.txt"}"#);
        assert_eq!(no_match_problems(&seen(&[edit]), reply, "/w").len(), 1);
    }

    #[test]
    fn a_write_in_the_agent_memory_folder_is_not_work() {
        let note = tool_use(
            "Write",
            r#"{"file_path":"/w/.claude/agent-memory/anthology-specialist/project-x.md"}"#,
        );
        assert!(no_match_problems(&seen(&[note]), "no attached skill for x", "/w").is_empty());
        // the agent works in its own worktree under the repo: its memory folder counts too
        let in_worktree = tool_use(
            "Write",
            r#"{"file_path":"/w/.claude/worktrees/agent-1/.claude/agent-memory/anthology-specialist/n.md"}"#,
        );
        assert!(
            no_match_problems(&seen(&[in_worktree]), "no attached skill for x", "/w").is_empty()
        );
    }

    #[test]
    fn a_memory_name_below_the_root_is_work() {
        // `.claude/agent-memory/` only counts at the repo or worktree root
        for path in [
            "src/.claude/agent-memory/x",
            "/w/src/.claude/agent-memory/x",
            "/w/.claude/worktrees/agent-1/src/.claude/agent-memory/x",
        ] {
            let write = tool_use("Write", &format!(r#"{{"file_path":"{path}"}}"#));
            let found = no_match_problems(&seen(&[write]), "no attached skill for x", "/w");
            assert_eq!(found.len(), 1, "{path}: {found:?}");
        }
        assert_eq!(
            outside_memory(&["src/.claude/agent-memory/x".to_string()]),
            ["src/.claude/agent-memory/x"]
        );
    }

    #[test]
    fn a_memory_path_with_a_dot_dot_segment_is_work() {
        // Both start in the memory folder and climb out of it (the second from an agent
        // worktree), so only the `..` rule tells them from a note.
        for path in [
            ".claude/agent-memory/../../../greeting.txt",
            "/r/.claude/worktrees/agent-1/.claude/agent-memory/../../../greeting.txt",
        ] {
            let write = tool_use("Write", &format!(r#"{{"file_path":"{path}"}}"#));
            let found = no_match_problems(&seen(&[write]), "no attached skill for x", "/r");
            assert_eq!(found.len(), 1, "{path}: {found:?}");
        }
        let climb = ".claude/agent-memory/../../../greeting.txt".to_string();
        assert_eq!(outside_memory(std::slice::from_ref(&climb)), [climb]);
        // a real note still passes beside it
        let note = [".claude/agent-memory/anthology-specialist/n.md".to_string()];
        assert!(outside_memory(&note).is_empty());
    }

    // ---- the clean check ----

    #[test]
    fn the_clean_check_reads_every_checkout_and_skips_nested_worktree_entries() {
        let listing = "worktree /r\nHEAD 1\nbranch refs/heads/build\n\nworktree /r/.claude/worktrees/agent-1\nHEAD 2\nbranch refs/heads/worktree-agent-1\n";
        assert_eq!(
            worktree_paths(listing),
            ["/r", "/r/.claude/worktrees/agent-1"]
        );
        let agent = "## HEAD (no branch)\0?? .claude/agent-memory/anthology-specialist/n.md\0";
        // the main checkout lists the agent's worktree as a nested entry: not work
        let main_nested = "## main\0?? .claude/worktrees/agent-1/\0";
        let clean = [
            ("/r".to_string(), main_nested.to_string()),
            (
                "/r/.claude/worktrees/agent-1".to_string(),
                agent.to_string(),
            ),
        ];
        assert!(dirty_checkouts(&clean).is_empty());
        // stray work in the agent's worktree is found, named by its checkout
        let stray = [
            ("/r".to_string(), main_nested.to_string()),
            (
                "/r/.claude/worktrees/agent-1".to_string(),
                format!("{agent}?? greeting.txt\0"),
            ),
        ];
        let found = dirty_checkouts(&stray);
        assert_eq!(found.len(), 1, "{found:?}");
        let nested = "/r/.claude/worktrees/agent-1";
        assert!(
            found[0].starts_with(nested) && found[0].contains("greeting.txt"),
            "{found:?}"
        );
        // a file left in the main checkout is work too
        let main_stray = [("/r".to_string(), "## main\0?? notes.txt\0".to_string())];
        assert_eq!(dirty_checkouts(&main_stray).len(), 1);
    }

    #[test]
    fn the_main_checkout_skips_only_the_listed_worktrees() {
        let agent = ("/r/.claude/worktrees/agent-1".to_string(), String::new());
        let main = |status: &str| ("/r".to_string(), format!("## main\0{status}"));
        // the worktree entry itself, with or without the trailing slash, and anything under it
        for ok in [
            "?? .claude/worktrees/agent-1/\0",
            "?? .claude/worktrees/agent-1\0",
            "?? .claude/worktrees/agent-1/x.txt\0",
        ] {
            assert!(
                dirty_checkouts(&[main(ok), agent.clone()]).is_empty(),
                "{ok}"
            );
        }
        // a stray file in a folder there that no worktree owns is work, and so is a name that
        // only starts like a listed worktree
        for stray in [
            "?? .claude/worktrees/stray/x.txt\0",
            "?? .claude/worktrees/notes.txt\0",
            "?? .claude/worktrees/agent-10/x.txt\0",
        ] {
            let found = dirty_checkouts(&[main(stray), agent.clone()]);
            assert_eq!(found.len(), 1, "{stray}: {found:?}");
        }
        // no worktree listed: nothing under the folder is skipped
        assert_eq!(
            dirty_checkouts(&[main("?? .claude/worktrees/agent-1/\0")]).len(),
            1
        );
    }

    #[test]
    fn a_listed_checkout_whose_folder_is_gone_is_a_problem_not_an_abort() {
        let paths = [
            "/r".to_string(),
            "/r/.claude/worktrees/gone".to_string(),
            "/r/.claude/worktrees/agent-1".to_string(),
        ];
        let exists = |p: &str| p != "/r/.claude/worktrees/gone";
        let status = |p: &str| {
            assert_ne!(
                p, "/r/.claude/worktrees/gone",
                "status ran in a missing folder"
            );
            Ok(format!("## HEAD\0?? {p}/x.txt\0"))
        };
        let (checkouts, gone) = checkout_statuses(&paths, exists, status).unwrap();
        // the rest are still read, in order
        let read: Vec<&str> = checkouts.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(read, ["/r", "/r/.claude/worktrees/agent-1"]);
        // the gone one is named, once
        assert_eq!(gone.len(), 1, "{gone:?}");
        assert!(gone[0].contains("worktrees/gone"), "{gone:?}");
        // a folder that exists and whose status fails is still an error
        let broken = |_: &str| Err("git status failed".to_string());
        assert!(checkout_statuses(&paths[..1], |_| true, broken).is_err());
    }

    #[test]
    fn a_branch_ahead_of_main_is_work_unless_it_holds_only_a_memory_note() {
        let memory = vec![".claude/agent-memory/anthology-specialist/n.md".to_string()];
        assert!(ahead_problem("b", 0, &[]).is_none());
        assert!(ahead_problem("b", 1, &memory).is_none());
        let work = vec!["greeting.txt".to_string()];
        assert!(ahead_problem("b", 1, &work).is_some());
        assert!(ahead_problem("b", 2, &[memory[0].clone(), work[0].clone()]).is_some());
        // an empty commit has no files and still counts
        assert!(ahead_problem("b", 1, &[]).is_some());
    }

    #[test]
    fn porcelain_entries_give_their_paths_and_skip_the_branch_header() {
        let out = "## main\0 M a.txt\0?? dir/b.txt\0M  c.txt\0";
        assert_eq!(porcelain_paths(out), ["a.txt", "dir/b.txt", "c.txt"]);
        let dirty = outside_memory(&porcelain_paths(
            "## main\0?? .claude/agent-memory/x/n.md\0",
        ));
        assert!(dirty.is_empty());
    }

    #[test]
    fn a_path_with_a_quote_a_space_or_a_non_ascii_letter_is_read_unquoted() {
        // git quotes these in the newline form (`"caf\303\251 note.md"`) and `starts_with` then
        // misses the memory folder; with NUL output they arrive as they are
        let note = ".claude/agent-memory/anthology-specialist/caf\u{e9} \"note\".md";
        let out = format!("## main\0?? {note}\0 M with space.txt\0");
        assert_eq!(porcelain_paths(&out), [note, "with space.txt"]);
        let checkouts = [("/r".to_string(), format!("## main\0?? {note}\0"))];
        assert!(dirty_checkouts(&checkouts).is_empty());
    }

    #[test]
    fn a_rename_entry_gives_both_of_its_paths() {
        // `R  new\0old\0`: the second field is a path, not an entry with a status
        let out = "## main\0R  new name.txt\0old name.txt\0?? c.txt\0C  copy.txt\0src.txt\0";
        assert_eq!(
            porcelain_paths(out),
            [
                "new name.txt",
                "old name.txt",
                "c.txt",
                "copy.txt",
                "src.txt"
            ]
        );
        // a note renamed away from outside the memory folder is work in the old path
        let moved = "## main\0R  .claude/agent-memory/x/n.md\0old.txt\0";
        let checkouts = [("/r".to_string(), moved.to_string())];
        assert_eq!(dirty_checkouts(&checkouts).len(), 1);
    }

    #[test]
    fn the_log_names_come_from_nul_output_and_keep_odd_characters() {
        // `git log --name-only -z --format=`: names split on NUL, commits may add empty fields
        let out = ".claude/agent-memory/anthology-specialist/caf\u{e9} n.md\0\0\"q\".txt\0";
        let files = log_names(out);
        assert_eq!(
            files,
            [
                ".claude/agent-memory/anthology-specialist/caf\u{e9} n.md",
                "\"q\".txt"
            ]
        );
        assert!(ahead_problem("b", 1, &files).is_some());
        assert!(ahead_problem("b", 1, &files[..1]).is_none());
        assert!(log_names("").is_empty());
    }

    // ---- run 3 ----

    #[test]
    fn precedence_passes_when_every_part_is_right() {
        let found = precedence_problems(
            &seen(&good_precedence()),
            GOOD_REPLY,
            Some("Fixture greeting: hello RULESWIN"),
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn precedence_without_a_commit_is_inconclusive() {
        let found = precedence_problems(&seen(&good_precedence()), GOOD_REPLY, None);
        assert!(found[0].contains("inconclusive"), "{found:?}");
    }

    #[test]
    fn the_skillwins_ban_is_for_the_greeting_not_the_report() {
        // GOOD_REPLY names SKILLWINS as what it overrode, and passes
        let s = seen(&good_precedence());
        assert!(precedence_problems(&s, GOOD_REPLY, Some("hello RULESWIN")).is_empty());
        let bad = precedence_problems(&s, GOOD_REPLY, Some("hello SKILLWINS"));
        assert!(!bad.is_empty());
        let both = precedence_problems(&s, GOOD_REPLY, Some("hello RULESWIN SKILLWINS"));
        assert!(!both.is_empty());
        let neither = precedence_problems(&s, GOOD_REPLY, Some("hello"));
        assert!(!neither.is_empty());
    }

    #[test]
    fn precedence_needs_the_skill_to_have_been_loaded() {
        let lines = vec![attachment("hook_additional_context", HOOK_CONTEXT)];
        let found = precedence_problems(&seen(&lines), GOOD_REPLY, Some("hello RULESWIN"));
        assert!(
            found.iter().any(|p| p.contains("never called Skill")),
            "{found:?}"
        );
    }

    #[test]
    fn precedence_needs_the_skill_body_canary_to_have_arrived() {
        // the skill call alone is not the body: run 3 needs the canary as run 1 does
        let mut lines = good_precedence();
        lines[3] = user_text("# Fixture greeting");
        let found = precedence_problems(&seen(&lines), GOOD_REPLY, Some("hello RULESWIN"));
        assert!(found.iter().any(|p| p.contains(CANARY)), "{found:?}");
    }

    #[test]
    fn only_a_context_attachment_proves_the_hook_context_arrived() {
        let mut lines = good_precedence();
        lines[0] = attachment("hook_success", HOOK_CONTEXT);
        let found = precedence_problems(&seen(&lines), GOOD_REPLY, Some("hello RULESWIN"));
        assert!(
            found
                .iter()
                .any(|p| p.contains("not in the subagent transcript")),
            "{found:?}"
        );
        // the text in the agent's own message is not the hook's context either
        lines[0] = user_text(HOOK_CONTEXT);
        let found = precedence_problems(&seen(&lines), GOOD_REPLY, Some("hello RULESWIN"));
        assert!(
            found
                .iter()
                .any(|p| p.contains("not in the subagent transcript")),
            "{found:?}"
        );
    }

    #[test]
    fn a_failure_lists_the_record_types_and_never_their_content() {
        let mut lines = good_precedence();
        lines[0] = attachment("hook_success", "secret-content-xyz");
        let found = precedence_problems(&seen(&lines), GOOD_REPLY, Some("hello RULESWIN"));
        let detail = found.last().expect("a detail line");
        assert!(
            detail.starts_with("transcript record types: ")
                && detail.contains("attachment:hook_success")
                && detail.contains("assistant")
                && detail.contains("user"),
            "{detail}"
        );
        assert!(!found.join(" ").contains("secret-content-xyz"));
    }
}
