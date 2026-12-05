//! The deny-first tool filter: what a helper job may use, and what is refused even inside its folder.

use std::path::{Path, PathBuf};

use anthology_helper::config::Mode;
use anthology_helper::filter::{Filter, FilterInput, build, path_globs};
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
    _tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let folder = root.join("job");
        let key_dir = root.join("keys");
        let private = vec![root.join("private-a"), root.join("private-b")];
        for d in [&folder, &key_dir, &private[0], &private[1]] {
            std::fs::create_dir_all(d).unwrap();
        }
        Fixture {
            folder,
            key_dir,
            private,
            _tmp: tmp,
        }
    }

    fn filter<'a>(&'a self, mode: Mode, f: impl FnOnce(&mut FilterInput<'a>)) -> Filter {
        let mut input = FilterInput {
            mode,
            folder: &self.folder,
            inputs_dir: None,
            wrapper: None,
            mcp_tools: &[],
            skills: &[],
            private_dirs: &self.private,
            key_dir: &self.key_dir,
        };
        f(&mut input);
        build(&input)
    }
}

const ALWAYS_OFF: [&str; 6] = [
    "WebFetch",
    "WebSearch",
    "Agent",
    "Task",
    "NotebookEdit",
    "SlashCommand",
];

#[test]
fn a_read_job_gets_no_tool_that_writes_or_runs() {
    let fx = Fixture::new();
    let inputs = fx.folder.join("inputs");
    let wrapper = fx.folder.join("run-tests");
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
        &format!("Read(/{}/**)", fx.folder.display())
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
    let glob = format!("/{}/**", fx.folder.display());
    for t in ["Read", "Edit", "Write", "Glob", "Grep"] {
        assert!(has(&f.allowed_tools, &format!("{t}({glob})")), "{t}");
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
    let inputs = fx.folder.parent().unwrap().join("inputs");
    std::fs::create_dir_all(&inputs).unwrap();
    let wrapper = fx.folder.parent().unwrap().join("run-tests");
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
    let ig = format!("/{}/**", inputs.display());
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
    let wrapper = fx.folder.join("w");
    let f = fx.filter(Mode::Write, |i| i.wrapper = Some(&wrapper));
    assert_eq!(f.allow_rules, f.allowed_tools);
}

#[test]
fn web_agent_and_task_tools_are_off_in_both_modes() {
    let fx = Fixture::new();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |_| {});
        for t in ALWAYS_OFF {
            assert!(has(&f.disallowed_tools, t), "{t}");
            assert!(
                !f.allowed_tools.iter().any(|r| tool_name(r) == t),
                "{t} allowed"
            );
        }
    }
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
    let skills = ["pdf".to_string()];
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
    assert!(!has(&f.disallowed_tools, "Skill"));
}

#[test]
fn env_files_and_the_key_folder_are_denied_even_inside_the_folder() {
    let fx = Fixture::new();
    // The folder is the parent of the key folder and of both private folders.
    let parent = fx.folder.parent().unwrap().to_path_buf();
    for mode in [Mode::Write, Mode::Read] {
        let f = fx.filter(mode, |i| i.folder = &parent);
        assert!(has(
            &f.allowed_tools,
            &format!("Read(/{}/**)", parent.display())
        ));
        for rule in [
            format!("Read(/{}/**)", fx.key_dir.display()),
            format!("Read(/{}/**)", fx.private[0].display()),
            format!("Read(/{}/**)", fx.private[1].display()),
            "Read(**/.env)".to_string(),
            "Read(**/.env.*)".to_string(),
            "Edit(**/.env)".to_string(),
            "Edit(**/.env.*)".to_string(),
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
fn a_symlinked_key_folder_is_denied_under_both_spellings() {
    let fx = Fixture::new();
    let link = fx.folder.parent().unwrap().join("keys-link");
    std::os::unix::fs::symlink(&fx.key_dir, &link).unwrap();
    let f = fx.filter(Mode::Write, |i| i.key_dir = &link);
    assert!(has(&f.deny_rules, &format!("Read(/{}/**)", link.display())));
    assert!(has(
        &f.deny_rules,
        &format!("Read(/{}/**)", fx.key_dir.display())
    ));
}

#[test]
fn a_symlinked_folder_gets_rules_for_both_spellings() {
    let fx = Fixture::new();
    let link = fx.folder.parent().unwrap().join("job-link");
    std::os::unix::fs::symlink(&fx.folder, &link).unwrap();
    let f = fx.filter(Mode::Write, |i| i.folder = &link);
    let given = format!("/{}/**", link.display());
    let real = format!("/{}/**", fx.folder.display());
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
    let link = fx.folder.parent().unwrap().join("l");
    std::os::unix::fs::symlink(&fx.folder, &link).unwrap();
    let given = format!("/{}/**", link.display());
    let real = format!("/{}/**", fx.folder.display());
    assert_eq!(path_globs(&link), [given, real.clone()]);
    assert_eq!(path_globs(&fx.folder), [real]);
    // A folder that does not exist yet has only the given spelling.
    let missing = fx.folder.join("not-there");
    assert_eq!(path_globs(&missing), [format!("/{}/**", missing.display())]);
    // A trailing slash does not double up.
    let slash = PathBuf::from(format!("{}/", fx.folder.display()));
    assert_eq!(path_globs(&slash), [format!("/{}/**", fx.folder.display())]);
    assert!(path_globs(Path::new("/x"))[0].starts_with("//x"));
}
