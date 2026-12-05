//! The deny-first tool filter: what a helper job may use, and what is refused even inside its folder.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use anthology_helper::config::Mode;
use anthology_helper::filter::{ALWAYS_OFF, Filter, FilterInput, build, parse_skill, path_globs};
use anthology_helper::mcp::McpTool;

/// The name of a rule: `Read(//a/**)` is `Read`.
fn tool_name(rule: &str) -> &str {
    rule.split('(').next().unwrap()
}

fn has(list: &[String], rule: &str) -> bool {
    list.iter().any(|r| r == rule)
}

struct Fixture {
    folder: PathBuf,
    key_dir: PathBuf,
    private: Vec<PathBuf>,
    run_dir: PathBuf,
    _tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let folder = root.join("job");
        let key_dir = root.join("keys");
        let private = vec![root.join("private-a"), root.join("private-b")];
        let run_dir = root.join("run");
        for d in [&folder, &key_dir, &private[0], &private[1], &run_dir] {
            std::fs::create_dir_all(d).unwrap();
        }
        Fixture {
            folder,
            key_dir,
            private,
            run_dir,
            _tmp: tmp,
        }
    }

    fn root(&self) -> &Path {
        self.folder.parent().unwrap()
    }

    fn input(&self, mode: Mode) -> FilterInput<'_> {
        FilterInput {
            mode,
            folder: &self.folder,
            inputs_dir: None,
            wrapper: None,
            mcp_tools: &[],
            skills: &[],
            private_dirs: &self.private,
            key_dir: &self.key_dir,
            run_dir: &self.run_dir,
        }
    }

    fn filter<'a>(&'a self, mode: Mode, f: impl FnOnce(&mut FilterInput<'a>)) -> Filter {
        self.try_filter(mode, f).unwrap()
    }

    fn try_filter<'a>(
        &'a self,
        mode: Mode,
        f: impl FnOnce(&mut FilterInput<'a>),
    ) -> Result<Filter, String> {
        let mut input = self.input(mode);
        f(&mut input);
        build(&input)
    }
}

fn glob(p: &Path) -> String {
    format!("/{}/**", p.display())
}

#[test]
fn a_read_job_gets_no_tool_that_writes_or_runs() {
    let fx = Fixture::new();
    let inputs = fx.root().join("inputs");
    let wrapper = fx.root().join("run-tests");
    let f = fx.filter(Mode::Read, |i| {
        i.inputs_dir = Some(&inputs);
        i.wrapper = Some(&wrapper);
    });
    assert!(!f.allowed_tools.is_empty());
    for rule in &f.allowed_tools {
        assert!(
            ["Read", "Glob", "Grep"].contains(&tool_name(rule)),
            "{rule}"
        );
    }
    for t in ["Bash", "Edit", "Write", "NotebookEdit"] {
        assert!(has(&f.disallowed_tools, t), "{t} must be disallowed");
    }
    // A read job never gets the test wrapper, even when one is passed.
    assert!(!f.allowed_tools.iter().any(|r| r.contains("run-tests")));
    // The read tools stay inside the folder.
    assert!(has(
        &f.allowed_tools,
        &format!("Read({})", glob(&fx.folder))
    ));
    assert!(!has(&f.allowed_tools, "Read"));
}

#[test]
fn a_write_job_without_tests_gets_no_shell() {
    let fx = Fixture::new();
    let f = fx.filter(Mode::Write, |_| {});
    assert!(
        !f.allowed_tools.iter().any(|r| tool_name(r) == "Bash"),
        "{:?}",
        f.allowed_tools
    );
    let g = glob(&fx.folder);
    for t in ["Read", "Edit", "Write", "Glob", "Grep"] {
        assert!(has(&f.allowed_tools, &format!("{t}({g})")), "{t}");
    }
    // A write job may not touch anything outside the folder.
    assert!(
        !f.allowed_tools.iter().any(|r| !r.contains('(')),
        "{:?}",
        f.allowed_tools
    );
}

#[test]
fn a_write_job_with_a_wrapper_gets_only_that_wrapper_and_the_inputs_for_reading() {
    let fx = Fixture::new();
    let inputs = fx.root().join("inputs");
    std::fs::create_dir_all(&inputs).unwrap();
    let wrapper = fx.root().join("run-tests");
    let f = fx.filter(Mode::Write, |i| {
        i.inputs_dir = Some(&inputs);
        i.wrapper = Some(&wrapper);
    });
    let w = wrapper.display();
    assert!(has(&f.allowed_tools, &format!("Bash({w})")));
    assert!(has(&f.allowed_tools, &format!("Bash({w}:*)")));
    let bash: Vec<_> = f
        .allowed_tools
        .iter()
        .filter(|r| tool_name(r) == "Bash")
        .collect();
    assert_eq!(bash.len(), 2, "{bash:?}");
    let ig = glob(&inputs);
    for t in ["Read", "Glob", "Grep"] {
        assert!(has(&f.allowed_tools, &format!("{t}({ig})")), "{t}");
    }
    for t in ["Edit", "Write"] {
        assert!(
            !has(&f.allowed_tools, &format!("{t}({ig})")),
            "{t} never writes the inputs"
        );
    }
}

#[test]
fn allow_rules_are_the_allowed_tools() {
    let fx = Fixture::new();
    let wrapper = fx.root().join("w");
    let f = fx.filter(Mode::Write, |i| i.wrapper = Some(&wrapper));
    assert_eq!(f.allow_rules, f.allowed_tools);
}

#[test]
fn the_always_off_tools_are_off_in_both_modes_and_denied_by_name() {
    let fx = Fixture::new();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |_| {});
        for t in ALWAYS_OFF {
            assert!(has(&f.disallowed_tools, t), "{t} not disallowed");
            assert!(has(&f.deny_rules, t), "{t} not denied");
            assert!(
                !f.allowed_tools.iter().any(|r| tool_name(r) == t),
                "{t} allowed"
            );
        }
    }
}

#[test]
fn the_always_off_list_has_the_pinned_tools() {
    for t in [
        "WebFetch",
        "WebSearch",
        "Agent",
        "Task",
        "NotebookEdit",
        "SlashCommand",
        "CronCreate",
        "CronDelete",
        "CronList",
        "EnterWorktree",
        "ExitWorktree",
        "ListAgents",
        "Monitor",
        "ReportFindings",
        "ScheduleWakeup",
        "SendMessage",
        "TaskStop",
        "Workflow",
    ] {
        assert!(ALWAYS_OFF.contains(&t), "{t}");
    }
    assert_eq!(ALWAYS_OFF.len(), 18);
}

#[test]
fn no_named_server_means_every_mcp_tool_is_off() {
    let fx = Fixture::new();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |_| {});
        assert!(has(&f.disallowed_tools, "mcp__*"));
        assert!(!f.allowed_tools.iter().any(|r| r.starts_with("mcp__")));
        // No skills named: the Skill tool is off too.
        assert!(has(&f.disallowed_tools, "Skill"));
        assert!(!f.allowed_tools.iter().any(|r| tool_name(r) == "Skill"));
    }
}

#[test]
fn a_named_tool_is_the_only_mcp_rule() {
    let fx = Fixture::new();
    let tools = [McpTool {
        server: "github".into(),
        tool: "create_issue".into(),
    }];
    let skills = [
        "pdf".to_string(),
        "anthology-superpowers:brainstorming".to_string(),
    ];
    let f = fx.filter(Mode::Write, |i| {
        i.mcp_tools = &tools;
        i.skills = &skills;
    });
    let mcp: Vec<_> = f
        .allowed_tools
        .iter()
        .filter(|r| r.starts_with("mcp__"))
        .collect();
    assert_eq!(mcp, ["mcp__github__create_issue"]);
    assert!(
        !f.disallowed_tools.iter().any(|r| r.starts_with("mcp__")),
        "{:?}",
        f.disallowed_tools
    );
    assert!(has(&f.allowed_tools, "Skill(pdf)"));
    assert!(has(
        &f.allowed_tools,
        "Skill(anthology-superpowers:brainstorming)"
    ));
    assert!(!has(&f.disallowed_tools, "Skill"));
}

#[test]
fn a_skill_or_tool_name_a_rule_cannot_hold_is_refused() {
    let fx = Fixture::new();
    for bad in ["*", "a)", "a b", "", "a(b"] {
        let skills = [bad.to_string()];
        let err = fx
            .try_filter(Mode::Write, |i| i.skills = &skills)
            .unwrap_err();
        assert!(err.contains("not a skill name"), "{bad:?}: {err}");
    }
    let tools = [McpTool {
        server: "a)".into(),
        tool: "b".into(),
    }];
    assert!(
        fx.try_filter(Mode::Write, |i| i.mcp_tools = &tools)
            .is_err()
    );
}

#[test]
fn parse_skill_takes_letters_digits_underscore_colon_and_dash_only() {
    assert_eq!(parse_skill("a_b-c:D9").unwrap(), "a_b-c:D9");
    for bad in ["", "*", "a*", "a b", "a/b", "a(b)", "a,b", "é"] {
        assert!(parse_skill(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn env_files_and_the_key_folder_are_denied_even_inside_the_folder() {
    let fx = Fixture::new();
    // The folder is the parent of the key folder and of both private folders.
    let parent = fx.root().to_path_buf();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |i| {
            i.folder = &parent;
            // The run folder sits inside this folder here, so use another one.
            i.run_dir = Path::new("/var/empty/run-x");
        });
        assert!(has(&f.allowed_tools, &format!("Read({})", glob(&parent))));
        for rule in [
            format!("Read({})", glob(&fx.key_dir)),
            format!("Read({})", glob(&fx.private[0])),
            format!("Read({})", glob(&fx.private[1])),
            "Read(**/.env)".to_string(),
            "Read(**/.env.*)".to_string(),
            "Edit(**/.env)".to_string(),
            "Edit(**/.env.*)".to_string(),
            // The relative forms match only below the job folder (measured), so the absolute
            // forms are what hold for an env file anywhere else.
            "Read(//**/.env)".to_string(),
            "Read(//**/.env.*)".to_string(),
            "Edit(//**/.env)".to_string(),
            "Edit(//**/.env.*)".to_string(),
            "Bash(git:*)".to_string(),
            "Bash(curl:*)".to_string(),
            "Bash(wget:*)".to_string(),
        ] {
            assert!(
                has(&f.deny_rules, &rule),
                "{rule} missing from {:?}",
                f.deny_rules
            );
        }
    }
}

#[test]
fn edit_is_denied_on_the_key_and_private_folders_the_inputs_and_the_wrapper() {
    let fx = Fixture::new();
    let inputs = fx.root().join("inputs");
    let wrapper = fx.root().join("run-tests");
    let f = fx.filter(Mode::Write, |i| {
        i.inputs_dir = Some(&inputs);
        i.wrapper = Some(&wrapper);
    });
    for dir in [&fx.key_dir, &fx.private[0], &fx.private[1], &inputs] {
        assert!(
            has(&f.deny_rules, &format!("Edit({})", glob(dir))),
            "{dir:?}"
        );
    }
    assert!(has(&f.deny_rules, &format!("Edit(/{})", wrapper.display())));
    // The inputs stay readable.
    assert!(!has(&f.deny_rules, &format!("Read({})", glob(&inputs))));
}

#[test]
fn the_run_folder_is_denied_for_read_and_edit() {
    let fx = Fixture::new();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |_| {});
        for t in ["Read", "Edit"] {
            assert!(
                has(&f.deny_rules, &format!("{t}({})", glob(&fx.run_dir))),
                "{mode:?} {t}"
            );
        }
    }
}

#[test]
fn inputs_inside_the_run_folder_stay_readable_while_the_rest_of_it_is_denied() {
    let fx = Fixture::new();
    let inputs = fx.run_dir.join("inputs");
    std::fs::create_dir_all(&inputs).unwrap();
    let f = fx.filter(Mode::Write, |i| i.inputs_dir = Some(&inputs));
    assert!(has(&f.allowed_tools, &format!("Read({})", glob(&inputs))));
    assert!(!has(&f.deny_rules, &format!("Read({})", glob(&fx.run_dir))));
    for file in ["settings.json", "mcp.json", "log.jsonl", "brief.md"] {
        assert!(
            has(
                &f.deny_rules,
                &format!("Read(/{}/{file})", fx.run_dir.display())
            ),
            "{file}"
        );
    }
    // Nothing in the run folder may be changed, the inputs included.
    assert!(has(&f.deny_rules, &format!("Edit({})", glob(&fx.run_dir))));
}

#[test]
fn a_symlinked_key_folder_is_denied_under_both_spellings() {
    let fx = Fixture::new();
    let link = fx.root().join("keys-link");
    std::os::unix::fs::symlink(&fx.key_dir, &link).unwrap();
    let f = fx.filter(Mode::Write, |i| i.key_dir = &link);
    assert!(has(&f.deny_rules, &format!("Read({})", glob(&link))));
    assert!(has(&f.deny_rules, &format!("Read({})", glob(&fx.key_dir))));
}

#[test]
fn a_symlinked_folder_gets_rules_for_both_spellings() {
    let fx = Fixture::new();
    let link = fx.root().join("job-link");
    std::os::unix::fs::symlink(&fx.folder, &link).unwrap();
    let f = fx.filter(Mode::Write, |i| i.folder = &link);
    let given = glob(&link);
    let real = glob(&fx.folder);
    for t in ["Read", "Edit", "Write", "Glob", "Grep"] {
        assert!(
            has(&f.allowed_tools, &format!("{t}({given})")),
            "{t} {given}"
        );
        assert!(has(&f.allowed_tools, &format!("{t}({real})")), "{t} {real}");
    }
}

#[test]
fn path_globs_gives_two_spellings_for_a_link_and_one_for_a_real_folder() {
    let fx = Fixture::new();
    let link = fx.root().join("l");
    std::os::unix::fs::symlink(&fx.folder, &link).unwrap();
    let given = glob(&link);
    let real = glob(&fx.folder);
    assert_eq!(path_globs(&link), [given, real.clone()]);
    assert_eq!(path_globs(&fx.folder), [real]);
    // A folder that does not exist yet has only the given spelling.
    let missing = fx.folder.join("not-there");
    assert_eq!(path_globs(&missing), [glob(&missing)]);
    // A trailing slash does not double up.
    let slash = PathBuf::from(format!("{}/", fx.folder.display()));
    assert_eq!(path_globs(&slash), [glob(&fx.folder)]);
    assert!(path_globs(Path::new("/x"))[0].starts_with("//x"));
}

/// Every path the rules cannot hold, with the part of the message that names why.
fn bad_paths() -> Vec<(PathBuf, &'static str)> {
    vec![
        (PathBuf::from("/tmp/a[x]"), "holds"),
        (PathBuf::from("/tmp/a*b"), "holds"),
        (PathBuf::from("/tmp/a?b"), "holds"),
        (PathBuf::from("/tmp/a{b}"), "holds"),
        (PathBuf::from("/tmp/a(b)"), "holds"),
        (PathBuf::from("/tmp/a b"), "holds"),
        (PathBuf::from("/tmp/a,b"), "holds"),
        (PathBuf::from("/tmp/a\\b"), "holds"),
        (PathBuf::from("/tmp/a\nb"), "holds"),
        (PathBuf::from("relative/path"), "absolute"),
        (PathBuf::from(""), "absolute"),
        (PathBuf::from("/"), "root"),
        (PathBuf::from("/tmp/../etc"), ".."),
        (PathBuf::from("/tmp/./x"), "."),
        (PathBuf::from("/tmp//x"), "empty"),
        (
            PathBuf::from(OsString::from_vec(b"/tmp/bad\xff".to_vec())),
            "UTF-8",
        ),
    ]
}

#[test]
fn a_job_folder_the_rules_cannot_hold_is_refused() {
    let fx = Fixture::new();
    for (bad, why) in bad_paths() {
        let err = fx.try_filter(Mode::Write, |i| i.folder = &bad).unwrap_err();
        assert!(err.contains("job folder"), "{bad:?}: {err}");
        assert!(err.contains(why), "{bad:?} wanted {why}: {err}");
    }
}

#[test]
fn every_path_the_rules_use_is_checked() {
    let fx = Fixture::new();
    let bad = PathBuf::from("/tmp/a*b");
    let list = [bad.clone()];
    let cases: Vec<(&str, Result<Filter, String>)> = vec![
        (
            "inputs folder",
            fx.try_filter(Mode::Write, |i| i.inputs_dir = Some(&bad)),
        ),
        (
            "test wrapper",
            fx.try_filter(Mode::Write, |i| i.wrapper = Some(&bad)),
        ),
        (
            "key folder",
            fx.try_filter(Mode::Write, |i| i.key_dir = &bad),
        ),
        (
            "run folder",
            fx.try_filter(Mode::Write, |i| i.run_dir = &bad),
        ),
        (
            "private folder",
            fx.try_filter(Mode::Write, |i| i.private_dirs = &list),
        ),
    ];
    for (what, got) in cases {
        let err = got.unwrap_err();
        assert!(err.starts_with(what), "{what}: {err}");
    }
    // A read job checks the wrapper too, though it never uses it.
    let err = fx
        .try_filter(Mode::Read, |i| i.wrapper = Some(&bad))
        .unwrap_err();
    assert!(err.starts_with("test wrapper"), "{err}");
}

#[test]
fn a_link_that_leads_to_a_folder_the_rules_cannot_hold_is_refused() {
    let fx = Fixture::new();
    let odd = fx.root().join("has space");
    std::fs::create_dir_all(&odd).unwrap();
    let link = fx.root().join("clean-link");
    std::os::unix::fs::symlink(&odd, &link).unwrap();
    let err = fx
        .try_filter(Mode::Write, |i| i.folder = &link)
        .unwrap_err();
    assert!(err.contains("job folder") && err.contains("holds"), "{err}");
}

#[test]
fn a_path_with_dots_dashes_and_underscores_is_accepted() {
    let fx = Fixture::new();
    let good = PathBuf::from("/tmp/helper-run_1.2/job-a1/");
    let f = fx.filter(Mode::Write, |i| i.folder = &good);
    assert!(has(
        &f.allowed_tools,
        "Read(//tmp/helper-run_1.2/job-a1/**)"
    ));
}

#[test]
fn a_wrapper_or_run_folder_inside_the_job_or_inputs_folder_is_refused() {
    let fx = Fixture::new();
    let inputs = fx.root().join("inputs");
    std::fs::create_dir_all(&inputs).unwrap();
    let in_job = fx.folder.join("run-tests");
    let in_inputs = inputs.join("run-tests");
    let run_in_job = fx.folder.join("run");
    let run_in_inputs = inputs.join("run");
    let e = fx
        .try_filter(Mode::Write, |i| i.wrapper = Some(&in_job))
        .unwrap_err();
    assert!(
        e.contains("test wrapper") && e.contains("job folder"),
        "{e}"
    );
    let e = fx
        .try_filter(Mode::Write, |i| {
            i.inputs_dir = Some(&inputs);
            i.wrapper = Some(&in_inputs);
        })
        .unwrap_err();
    assert!(
        e.contains("test wrapper") && e.contains("inputs folder"),
        "{e}"
    );
    let e = fx
        .try_filter(Mode::Write, |i| i.run_dir = &run_in_job)
        .unwrap_err();
    assert!(e.contains("run folder") && e.contains("job folder"), "{e}");
    let e = fx
        .try_filter(Mode::Write, |i| {
            i.inputs_dir = Some(&inputs);
            i.run_dir = &run_in_inputs;
        })
        .unwrap_err();
    assert!(
        e.contains("run folder") && e.contains("inputs folder"),
        "{e}"
    );
    // The folder itself counts as inside.
    let e = fx
        .try_filter(Mode::Write, |i| i.wrapper = Some(&fx.folder))
        .unwrap_err();
    assert!(e.contains("job folder"), "{e}");
}

#[test]
fn nesting_is_seen_through_a_link() {
    let fx = Fixture::new();
    let link = fx.root().join("job-link");
    std::os::unix::fs::symlink(&fx.folder, &link).unwrap();
    // The wrapper is spelled through the link; the job folder is spelled the real way.
    let wrapper = link.join("run-tests");
    let e = fx
        .try_filter(Mode::Write, |i| i.wrapper = Some(&wrapper))
        .unwrap_err();
    assert!(e.contains("job folder"), "{e}");
}

#[test]
fn a_wrapper_next_to_the_inputs_in_the_run_folder_is_fine() {
    let fx = Fixture::new();
    let inputs = fx.run_dir.join("inputs");
    let wrapper = fx.run_dir.join("run-tests");
    std::fs::create_dir_all(&inputs).unwrap();
    let f = fx.filter(Mode::Write, |i| {
        i.inputs_dir = Some(&inputs);
        i.wrapper = Some(&wrapper);
    });
    assert!(has(
        &f.allowed_tools,
        &format!("Bash({})", wrapper.display())
    ));
}
