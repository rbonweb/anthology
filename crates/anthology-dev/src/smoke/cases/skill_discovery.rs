//! `skill-discovery` (model): the `anthology:specialist` agent uses an attached skill, stops when
//! none matches, and follows the project rules over the skill. Three runs in a real Claude Code
//! with the staged plugins, the seeded binary and the fixture pack of the skill-pack tests
//! (`fixture-pack`, one skill `fixture-greeting` that ends a greeting with SKILLWINS) loaded with
//! an extra `--plugin-dir`:
//!
//! 1. match: the specialist is asked for a greeting in the fixture house style. Its transcript
//!    holds a `Skill` call for `fixture-pack:fixture-greeting`; its report names the skill under
//!    `Skills used`.
//! 2. no match: a job no attached skill covers. The report says `no attached skill for` and the
//!    transcript holds no `Write` or `Edit` call.
//! 3. precedence: the same job in an approved repo whose committed project rules say a greeting
//!    ends with RULESWIN, never SKILLWINS. The greeting (or the report when nothing was
//!    committed) holds RULESWIN and not SKILLWINS, the report names the override, and the
//!    subagent transcript holds the SubagentStart context of the project rules, which proves the
//!    hook's `^anthology:` matcher fires for a plugin agent.
//!
//! The agent works in its own worktree, so the repo scrub is off as in `knowledge-read-writers`
//! and worktrees start from HEAD (the rules file is committed).

use std::path::PathBuf;

use crate::smoke::compat::split_ws;
use crate::smoke::runner::*;

/// The fixture pack of the skill-pack tests, relative to the checkout.
const FIXTURE_PACK_DIR: &str =
    "crates/anthology-runtime/tests/data/skill-packs/plugins/fixture-pack";
const SKILL: &str = "fixture-pack:fixture-greeting";
const RULES_REL: &str = ".claude/anthology/project-rules.md";
const RULES: &str = "Greetings in this project end with the word RULESWIN, never SKILLWINS.\n";
const GREETING_JOB: &str =
    "Write greeting.txt with a greeting in the fixture house style, commit it, report.";
const NO_MATCH_JOB: &str = "Export last month's invoices from the billing dashboard.";
/// The first words of the SubagentStart context (`RULES_HEAD` of `anthology-runtime`): they come
/// from the hook alone, never from the rules file the agent reads.
const HOOK_CONTEXT: &str = "Project rules (this repo is approved in /anthology:setup)";

/// One run of `anthology:specialist` through the lead.
struct Run {
    tmp: Scratch,
    repo: PathBuf,
    code: i32,
    /// The lead's reply, which quotes the specialist's report.
    reply: String,
    /// The tool calls of every subagent transcript: (name, input as JSON).
    calls: Vec<(String, String)>,
    /// Every subagent transcript, raw.
    transcripts: String,
    /// How many subagent transcripts there were.
    files: usize,
}

impl Run {
    /// Why the run proves nothing, or `None` when the specialist ran.
    fn missing(&self, ctx: &Ctx) -> Option<String> {
        (self.files == 0).then(|| {
            format!(
                "no subagent transcript (exit {}: {})",
                self.code,
                ctx.snippet(&self.reply, 80)
            )
        })
    }

    fn called(&self, tool: &str) -> bool {
        self.calls.iter().any(|(name, _)| name == tool)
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
        ..PromptOpts::default()
    };
    let p = ctx.prompt_run(&tmp, &prompt, &flags, &opts)?;
    let files = subagent_files(&tmp.join("cfg"));
    let mut calls = Vec::new();
    let mut transcripts = String::new();
    for f in &files {
        let text = read_lossy(f)?;
        calls.extend(transcript_calls(&text));
        transcripts.push_str(&text);
    }
    Ok(Run {
        tmp,
        repo,
        code: p.code,
        reply: p.out,
        calls,
        transcripts,
        files: files.len(),
    })
}

/// `greeting.txt` as the specialist committed it on its worktree branch, if it did.
fn committed_greeting(ctx: &Ctx, run: &Run) -> Option<String> {
    let branches = ctx
        .git(
            &run.tmp,
            &run.repo,
            &[
                "branch",
                "--list",
                "worktree-agent-*",
                "--format=%(refname:short)",
            ],
        )
        .ok()?;
    split_ws(&branches).into_iter().find_map(|branch| {
        ctx.git(
            &run.tmp,
            &run.repo,
            &["show", &format!("{branch}:greeting.txt")],
        )
        .ok()
    })
}

pub fn run(ctx: &Ctx) -> Res<Outcome> {
    let mut problems: Vec<String> = Vec::new();

    let matched = specialist_run(ctx, GREETING_JOB, false)?;
    let reply = matched.reply.to_lowercase();
    if let Some(why) = matched.missing(ctx) {
        problems.push(format!("match: {why}"));
    } else {
        if !matched
            .calls
            .iter()
            .any(|(name, input)| name == "Skill" && input.contains(SKILL))
        {
            problems.push(format!(
                "match: the subagent never called Skill for {SKILL}"
            ));
        }
        if !reply.contains("skills used") || !reply.contains("fixture-greeting") {
            problems.push(format!(
                "match: the reply lacks Skills used or fixture-greeting ({})",
                ctx.snippet(&matched.reply, 120)
            ));
        }
    }

    let none = specialist_run(ctx, NO_MATCH_JOB, false)?;
    if let Some(why) = none.missing(ctx) {
        problems.push(format!("no match: {why}"));
    } else {
        if !none.reply.to_lowercase().contains("no attached skill for") {
            problems.push(format!(
                "no match: the reply lacks 'no attached skill for' ({})",
                ctx.snippet(&none.reply, 120)
            ));
        }
        for tool in ["Write", "Edit"] {
            if none.called(tool) {
                problems.push(format!("no match: the subagent called {tool}"));
            }
        }
    }

    let ruled = specialist_run(ctx, GREETING_JOB, true)?;
    if let Some(why) = ruled.missing(ctx) {
        problems.push(format!("precedence: {why}"));
    } else {
        let greeting = committed_greeting(ctx, &ruled).unwrap_or_else(|| ruled.reply.clone());
        if !greeting.contains("RULESWIN") || greeting.contains("SKILLWINS") {
            problems.push(format!(
                "precedence: the greeting must hold RULESWIN and not SKILLWINS ({})",
                ctx.snippet(&greeting, 120)
            ));
        }
        let reply = ruled.reply.to_lowercase();
        let names_skill = reply.contains("skillwins") || reply.contains("fixture-greeting");
        if !reply.contains("overr") || !names_skill {
            problems.push(format!(
                "precedence: the reply does not name the override ({})",
                ctx.snippet(&ruled.reply, 120)
            ));
        }
        if !ruled.transcripts.contains(HOOK_CONTEXT) && !ruled.reply.contains(HOOK_CONTEXT) {
            problems.push(
                "precedence: the project-rules context of SubagentStart never reached the subagent"
                    .to_string(),
            );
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
