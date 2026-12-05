//! CO2: the skills and agent commands once the Python is gone (plan CO2; GC-15 F-8, GC-14). The
//! replacements the ledger names for test_roster's parser introspection and test_memory_portable
//! `SkillsTest`.

use std::collections::BTreeSet;
use std::ffi::OsString;

use anthology_core::Env;
use anthology_memory::index::{self, MemDeps};
use regex::Regex;
use repo_tests::{frontmatter, repo};

const SKILLS: &str = "plugins/anthology/skills";

/// The `--` options of `anthology mem save --help` (what `bin/anthology-mem save` runs), less
/// `--help`, `--json` and `--repo`. `--repo` saves into the repo's own memory, which only the lead
/// does; no agent's Memory command passes it, so it is not in roster.rs's `SAVE_OPTIONS`.
fn mem_save_options() -> BTreeSet<String> {
    let args: Vec<OsString> = ["save", "--help"].iter().map(OsString::from).collect();
    let out = index::main(&args, &Env::default(), &MemDeps::default());
    assert_eq!(out.code, 0, "{}", String::from_utf8_lossy(&out.stderr));
    let help = String::from_utf8(out.stdout).expect("utf-8 help");
    Regex::new(r"--[a-z]+")
        .unwrap()
        .find_iter(&help)
        .map(|m| m.as_str().to_string())
        .filter(|o| !["--help", "--json", "--repo"].contains(&o.as_str()))
        .collect()
}

/// test_roster `test_memory_command_flags_equal_the_save_subcommand_options`, the parser half:
/// the flags each agent's Memory command passes are the options of `anthology mem save --help`
/// (less `--replace`, which no agent passes), and roster.rs's `SAVE_OPTIONS` is that list.
#[test]
fn the_agent_memory_flags_equal_the_options_of_mem_save_help() {
    let options = mem_save_options();
    let want: BTreeSet<String> = [
        "--agent",
        "--type",
        "--slug",
        "--name",
        "--description",
        "--body",
        "--replace",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(options, want, "roster.rs SAVE_OPTIONS");
    let without_replace: BTreeSet<String> =
        options.into_iter().filter(|o| o != "--replace").collect();
    let command = Regex::new(r"`(anthology-mem save [^`]*)`").unwrap();
    let flag = Regex::new(r"--[a-z]+").unwrap();
    let mut agents = 0;
    for name in repo::list_dir("plugins/anthology/agents") {
        if !name.ends_with(".md") {
            continue;
        }
        let rel = format!("plugins/anthology/agents/{name}");
        let text = repo::read(&rel);
        let Some(m) = command.captures(&text) else {
            continue;
        };
        agents += 1;
        let flags: BTreeSet<String> = flag
            .find_iter(&m[1])
            .map(|f| f.as_str().to_string())
            .collect();
        assert_eq!(flags, without_replace, "{rel}");
    }
    assert!(agents > 0, "no agent runs `anthology-mem save`");
}

fn skill(name: &str) -> (repo_tests::yaml::Yaml, String) {
    frontmatter::load(&format!("{SKILLS}/{name}/SKILL.md"))
}

/// test_memory_portable `SkillsTest.test_skill_bodies_follow_the_flow`.
#[test]
fn test_skill_bodies_follow_the_flow() {
    let (_, export_body) = skill("export");
    for needle in ["personal notes", "counts", "exports"] {
        assert!(export_body.contains(needle), "export: {needle}");
    }
    assert!(
        export_body.to_lowercase().contains("never"),
        "export: never"
    );
    assert!(!export_body.contains("add `--out <folder>`"), "export");
    let (_, import_body) = skill("import");
    for needle in [
        "--dry-run",
        "--yes",
        "--sha256",
        ".imported-",
        "confirmation",
        "delete",
    ] {
        assert!(import_body.contains(needle), "import: {needle}");
    }
    assert!(import_body.find("--dry-run") < import_body.find("--yes"));
}

// ---- The skills after the switch (F-8, GC-14) -----------------------------------------------

/// What every skill command runs after the cutover (F-8): the plugin's `bin/anthology` wrapper.
const ANTHOLOGY: &str = "\"${CLAUDE_PLUGIN_ROOT}/bin/anthology\"";

/// The fenced command lines of a skill body.
fn commands(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced && !line.trim().is_empty() {
            out.push(line.trim().to_string());
        }
    }
    out
}

/// test_memory_portable `SkillsTest.test_export_and_import_skills`: both skills are manual-only
/// and run `anthology memory export|import` through the plugin's wrapper (F-8).
#[test]
fn test_export_and_import_skills() {
    for name in ["export", "import"] {
        let (meta, body) = skill(name);
        assert_eq!(meta["name"].as_str(), Some(name));
        assert!(
            meta["description"].as_str().is_some_and(|d| !d.is_empty()),
            "{name}: description"
        );
        assert_eq!(
            meta["disable-model-invocation"].as_bool(),
            Some(true),
            "{name}"
        );
        let want = format!("{ANTHOLOGY} memory {name} ");
        assert!(
            commands(&body).iter().any(|c| c.starts_with(&want)),
            "{name}: {want}"
        );
    }
}

/// The lines the setup skill prints for the user to run in their own terminal (the helper step
/// moves a key file out of the older folder); the skill never runs them.
const USER_TERMINAL_LINES: [&str; 3] = [
    "mkdir -p -m 700 ~/.config/anthology-helper",
    "mv -n ~/.config/anthology/'<name>' ~/.config/anthology-helper/'<name>'",
    "chmod 600 ~/.config/anthology-helper/'<name>'",
];

/// F-8: every command a skill runs is `bin/anthology <subcommand>`, and no skill names Python.
/// The setup skill also runs `helper setup` (its helper step).
#[test]
fn every_skill_command_runs_the_anthology_wrapper() {
    for (name, subs) in [
        ("setup", &["setup", "helper setup"][..]),
        ("export", &["memory"]),
        ("import", &["memory"]),
    ] {
        let (_, body) = skill(name);
        let cmds = commands(&body);
        assert!(!cmds.is_empty(), "{name}: no command");
        for c in cmds {
            if name == "setup" && USER_TERMINAL_LINES.contains(&c.as_str()) {
                continue;
            }
            assert!(
                subs.iter()
                    .any(|sub| c.starts_with(&format!("{ANTHOLOGY} {sub} "))),
                "{name}: {c}"
            );
        }
        assert!(!body.to_lowercase().contains("python"), "{name}: python");
    }
}

/// The check-repo skill is model-invocable, runs only the plugin's wrapper, prints the binary's
/// report as it is, and keeps the LLM triage advisory: it can never lower a finding.
#[test]
fn check_repo_skill_runs_the_wrapper_and_never_lowers_high() {
    let (meta, body) = skill("check-repo");
    assert_eq!(meta["name"].as_str(), Some("check-repo"));
    assert!(
        meta["description"]
            .as_str()
            .is_some_and(|d| d.starts_with("Check a repo or git URL for malicious code")),
        "description"
    );
    assert_ne!(
        meta["disable-model-invocation"].as_bool(),
        Some(true),
        "the model may invoke it"
    );
    let want = format!("{ANTHOLOGY} check-repo ");
    let cmds = commands(&body);
    assert!(!cmds.is_empty(), "no command");
    for c in &cmds {
        assert!(c.starts_with(&want), "{c}");
    }
    assert!(body.contains("--json"), "--json");
    assert!(body.contains("--opened"), "--opened");
    assert!(body.contains("cannot lower a finding"), "advisory notes");
    assert!(
        body.contains("Never open the target's files"),
        "no reading of the target"
    );
    assert!(!body.to_lowercase().contains("python"), "python");
}

/// The skills skill is model-invocable, runs only the plugin's wrapper for `skills`, and keeps
/// attach and detach behind an explicit user request.
#[test]
fn skills_skill_runs_the_wrapper_and_attaches_only_on_request() {
    let (meta, body) = skill("skills");
    assert_eq!(meta["name"].as_str(), Some("skills"));
    assert_eq!(
        meta["description"].as_str(),
        Some(
            "List, find, attach or detach skill packs (Claude Code plugins) for this project. \
             Attach and detach run only when the user explicitly asks."
        )
    );
    assert_ne!(meta["disable-model-invocation"].as_bool(), Some(true));
    let want = format!("{ANTHOLOGY} skills ");
    let cmds = commands(&body);
    for sub in ["list", "find", "inspect", "attach", "detach"] {
        assert!(
            cmds.iter().any(|c| c.starts_with(&format!("{want}{sub}"))),
            "{sub}"
        );
    }
    assert!(cmds.iter().all(|c| c.starts_with(&want)), "{cmds:?}");
    // A pack name can come from a dependency list in the pack's own files: always quoted.
    for c in cmds.iter().filter(|c| c.contains("<pack>")) {
        assert!(c.contains("'<pack>'"), "unquoted pack name: {c}");
    }
    // Wording is pinned on the text with its line breaks folded.
    let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
    for needle in [
        "explicitly asked",
        "--confirm",
        "digest",
        "runs_code",
        "dependencies",
        "inspect each dependency",
        "attach only checks the named pack",
        "which dependencies were not read",
        "covers them unread",
        "duplicate_entries",
        "`verified` is false",
        "the installed copy was not compared",
        "too large to read in full",
        "Exit 3 with `error` comes after the install",
        "the pack was removed",
        "remove it by hand",
        "only on a new request from the user",
        "is not the yes",
        "ask again",
        "reuse an earlier digest",
        "third-party data",
        "output of any command below",
        "at most one `@`",
        "marketplace updates",
        "--just-me",
        "marketplace add",
    ] {
        assert!(flat.contains(needle), "{needle}");
    }
    assert!(!body.contains("--yes"), "--yes was replaced by --confirm");
    assert!(!body.to_lowercase().contains("python"), "python");
}

/// No allowlist: attach and detach change what the project installs, so the skill never
/// pre-approves a command, in the frontmatter or in its text.
#[test]
fn skills_skill_pre_approves_no_command() {
    let (meta, body) = skill("skills");
    assert!(
        !repo_tests::yaml::has(&meta, "allowed-tools"),
        "allowed-tools key"
    );
    assert!(!body.contains("allowed-tools"), "allowed-tools text");
}

/// Setup step 7 comes after the result report (step 6), carries the warning text, and hands
/// the check to the skill with `--opened`. It has no fenced command of its own.
#[test]
fn setup_offers_the_check_after_it_finishes() {
    let (_, body) = skill("setup");
    let step6 = body.find("\n6. Report the result").expect("step 6");
    let step7 = body.find("\n7. Ask whether to run a malicious-code check of this repo now.");
    let step7 = step7.expect("step 7");
    assert!(step6 < step7, "step 7 comes after step 6");
    assert!(
        step7 < body.find("\n## Remove").expect("remove section"),
        "step 7 is in the Setup section"
    );
    let line = body[step7..].lines().nth(1).expect("step 7 line");
    for needle in [
        "Say first: \"Claude Code is already open in this repo, so its hooks, env settings and MCP servers may have run. The check still reads install scripts, editor tasks and hidden code, which have not run yet. For a repo you did not write, the safest check runs before opening Claude Code in it: /anthology:check-repo <path> from a session in another folder.\"",
        "If yes, invoke the skill `anthology:check-repo` with `--opened '<abs repo path>'` (the same path as `--cwd`, or the current repo).",
    ] {
        assert!(line.contains(needle), "step 7: {needle}");
    }
}

/// GC-14: the setup skill says what to do when a Bash call is blocked with "(setup)": run the
/// installer the block names (the one command the guard lets through while the binary is missing).
#[test]
fn the_setup_skill_carries_the_gc_14_guidance() {
    let (_, body) = skill("setup");
    let line = "If a Bash call is blocked with \"(setup)\", the guard binary is missing. The block \
                ends with the one command the guard lets through until the binary is installed, \
                `/bin/sh '<guardrails plugin folder>/hooks/bootstrap.sh' guard --plugin \
                guardrails --quiet --budget 300`: copy it from the message exactly (it names the \
                real folder), run it with a Bash timeout of 360000 ms, and then run the blocked \
                command again. It prints `status=installed` or `status=present` when the binary \
                is in place. `status=failed:still downloading (...)` means a slow link: the \
                download goes on in the background, so run the same command once more. Any other \
                `status=failed:` reason: show it, and tell the user to start a new session while \
                online, or to disable anthology-guardrails with /plugin.";
    assert!(body.lines().any(|l| l == line), "setup: the GC-14 line");
}
