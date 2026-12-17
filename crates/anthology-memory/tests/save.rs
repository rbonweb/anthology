//! `anthology-mem save --repo` and `anthology-mem reindex`: repo-level notes written through the
//! same checks as an agent note, and the index rebuilt from the notes alone. The tests run the
//! real binary in a throw-away git repository (run `cargo build -p anthology-cli` first when this
//! crate is tested alone).

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use anthology_core::Env;
use anthology_core::git::RealGit;
use anthology_memory::approve::approve;
use anthology_memory::index::notes;
use anthology_testkit::mem::{MemCase, needs_git, try_git};
use anthology_testkit::run::Output;

const REPO_NOTE: &str = ".claude/memory/project-eval-probe.md";
const REPO_INDEX: &str = ".claude/memory/MEMORY.md";
const AGENT_INDEX: &str = ".claude/agent-memory/anthology-scout/MEMORY.md";
const CONFLICT: &str = "<<<<<<< HEAD\n- [ours](a.md)\n=======\n- [theirs](b.md)\n>>>>>>> other\n";

fn run_mem(env: &Env, cwd: &Path, args: &[&str]) -> Output {
    let mut argv = vec!["mem"];
    argv.extend_from_slice(args);
    anthology_testkit::run_bin(&argv, b"", env, cwd)
}

struct Case {
    case: MemCase,
    repo: PathBuf,
}

impl Case {
    /// A repo approved in `/anthology:setup`, as repo memory needs.
    fn new() -> Case {
        let c = Case::unapproved();
        approve(&c.repo, &c.case.env, &RealGit).expect("approve");
        c
    }

    /// A repo that setup has not approved.
    fn unapproved() -> Case {
        let case = MemCase::new();
        let repo = case.make_repo("repo", None);
        Case { case, repo }
    }

    fn git(&self, args: &[&str]) -> Output {
        try_git(&self.case.env, &self.repo, args)
    }

    /// Does git ignore `rel` (`check-ignore -q` exits 0)?
    fn ignored(&self, rel: &str) -> bool {
        self.git(&["check-ignore", "-q", "--", rel]).code == 0
    }

    fn run(&self, args: &[&str]) -> Output {
        run_mem(&self.case.env, &self.repo, args)
    }

    /// `save --repo` with the default text, `kw` replacing a flag's value.
    fn save_repo(&self, kw: &[(&str, &str)]) -> Output {
        let mut flags = vec![
            ("type", "project"),
            ("slug", "eval-probe"),
            ("name", "Eval probe"),
            ("description", "How the probe works"),
            ("body", "Body."),
        ];
        for (k, v) in kw {
            match flags.iter_mut().find(|f| f.0 == *k) {
                Some(f) => f.1 = v,
                None => flags.push((k, v)),
            }
        }
        let mut argv: Vec<String> = vec!["save".into(), "--repo".into()];
        for (k, v) in flags {
            argv.push(format!("--{k}"));
            argv.push(v.to_string());
        }
        let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
        self.run(&argv)
    }

    /// `save --repo` with no `--slug`, so the slug comes from `name`.
    fn save_repo_unslugged(&self, name: &str) -> Output {
        self.run(&[
            "save",
            "--repo",
            "--type",
            "project",
            "--name",
            name,
            "--description",
            "How the probe works",
            "--body",
            "Body.",
        ])
    }

    fn save_agent(&self) -> Output {
        self.run(&[
            "save",
            "--agent",
            "scout",
            "--type",
            "feedback",
            "--slug",
            "terse",
            "--name",
            "Terse",
            "--description",
            "Keep it short",
            "--body",
            "Short.",
        ])
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.repo.join(rel)).expect("read")
    }

    fn overwrite(&self, rel: &str, text: &str) {
        fs::write(self.repo.join(rel), text).expect("write");
    }
}

fn ok(out: Output) -> Output {
    assert_eq!(out.code, 0, "{}", out.stderr_text());
    out
}

#[test]
fn save_repo_writes_note_and_index() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo(&[]);
    assert_eq!(
        (p.code, p.stdout_text(), p.stderr_text()),
        (
            0,
            format!("created {REPO_NOTE} in {}\n", c.repo.display()),
            String::new()
        )
    );
    let n = notes::parse_note(&c.repo.join(REPO_NOTE)).expect("note");
    assert_eq!(
        (n.name.as_str(), n.kind.as_deref(), n.description.as_str()),
        ("Eval probe", Some("project"), "How the probe works")
    );
    assert!(
        c.read(REPO_INDEX)
            .contains("- [Eval probe](project-eval-probe.md) — How the probe works")
    );
    assert!(!c.repo.join(".claude/agent-memory").exists());
    // The same name again needs --replace, as for an agent note.
    let again = c.save_repo(&[]);
    assert_eq!(again.code, 1);
    assert!(again.stderr_text().contains("--replace"));
}

#[test]
fn save_repo_refuses_a_user_note() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo(&[("type", "user")]);
    assert_eq!(p.code, 1);
    assert!(p.stderr_text().contains("personal"), "{}", p.stderr_text());
    assert!(!c.repo.join(".claude").exists());
}

#[test]
fn save_repo_refuses_a_home_path() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo(&[("body", "Kept in /Users/someone/work/notes.")]);
    assert_eq!(p.code, 1);
    assert!(p.stderr_text().contains("home path"), "{}", p.stderr_text());
    assert!(!p.stderr_text().contains("someone"));
    assert!(!c.repo.join(".claude").exists());
}

#[test]
fn save_repo_refuses_a_symlinked_dir() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let elsewhere = c.case.tmp.join("elsewhere");
    fs::create_dir(&elsewhere).expect("mkdir");
    fs::create_dir(c.repo.join(".claude")).expect("mkdir");
    symlink(&elsewhere, c.repo.join(".claude/memory")).expect("symlink");
    let p = c.save_repo(&[]);
    assert_eq!(p.code, 1);
    assert!(p.stderr_text().contains("symlink"), "{}", p.stderr_text());
    assert_eq!(fs::read_dir(&elsewhere).expect("ls").count(), 0);
}

#[test]
fn reindex_rebuilds_a_conflicted_index() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    ok(c.save_repo(&[]));
    let good = c.read(REPO_INDEX);
    c.overwrite(REPO_INDEX, CONFLICT);
    let p = ok(c.run(&["reindex", "--repo"]));
    assert_eq!(p.stdout_text(), format!("reindexed {REPO_INDEX}\n"));
    assert_eq!(c.read(REPO_INDEX), good);
    // Nothing left to fix the second time.
    let p = ok(c.run(&["reindex", "--repo"]));
    assert_eq!(p.stdout_text(), format!("unchanged {REPO_INDEX}\n"));
}

#[test]
fn reindex_agent_rebuilds_only_that_agent() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    ok(c.save_repo(&[]));
    ok(c.save_agent());
    let good = c.read(AGENT_INDEX);
    c.overwrite(AGENT_INDEX, CONFLICT);
    c.overwrite(REPO_INDEX, CONFLICT);
    ok(c.run(&["reindex", "--agent", "scout"]));
    assert_eq!(c.read(AGENT_INDEX), good);
    assert_eq!(c.read(REPO_INDEX), CONFLICT);
    let p = c.run(&["reindex", "--agent", "nobody"]);
    assert_eq!(p.code, 1);
    assert!(p.stderr_text().contains("unknown agent"));
}

#[test]
fn reindex_all_covers_agents_and_repo() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    ok(c.save_repo(&[]));
    ok(c.save_agent());
    let (repo_good, agent_good) = (c.read(REPO_INDEX), c.read(AGENT_INDEX));
    c.overwrite(REPO_INDEX, CONFLICT);
    c.overwrite(AGENT_INDEX, CONFLICT);
    let p = ok(c.run(&["reindex", "--all"]));
    assert_eq!(
        p.stdout_text(),
        format!("reindexed {REPO_INDEX}\nreindexed {AGENT_INDEX}\n")
    );
    assert_eq!(c.read(REPO_INDEX), repo_good);
    assert_eq!(c.read(AGENT_INDEX), agent_good);
}

#[test]
fn reindex_refuses_a_symlinked_dir() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let elsewhere = c.case.tmp.join("elsewhere");
    fs::create_dir(&elsewhere).expect("mkdir");
    fs::write(
        elsewhere.join("project-x.md"),
        "---\nname: x\ndescription: d\nmetadata:\n  type: project\n---\n\nb\n",
    )
    .expect("write");
    fs::create_dir(c.repo.join(".claude")).expect("mkdir");
    symlink(&elsewhere, c.repo.join(".claude/memory")).expect("symlink");
    let p = c.run(&["reindex", "--repo"]);
    assert_eq!(p.code, 1);
    assert!(p.stderr_text().contains("symlink"), "{}", p.stderr_text());
    assert!(!elsewhere.join("MEMORY.md").exists());
}

#[test]
fn agent_and_repo_are_exclusive() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.run(&[
        "save",
        "--agent",
        "scout",
        "--repo",
        "--type",
        "project",
        "--slug",
        "x",
        "--name",
        "n",
        "--description",
        "d",
        "--body",
        "b",
    ]);
    assert_eq!(p.code, 2);
    assert!(
        p.stderr_text().contains("not allowed with"),
        "{}",
        p.stderr_text()
    );
    // One of them is needed.
    let p = c.run(&[
        "save",
        "--type",
        "project",
        "--slug",
        "x",
        "--name",
        "n",
        "--description",
        "d",
        "--body",
        "b",
    ]);
    assert_eq!(p.code, 2);
    for args in [
        &["reindex", "--agent", "scout", "--repo"][..],
        &["reindex", "--all", "--repo"],
        &["reindex"],
    ] {
        assert_eq!(c.run(args).code, 2, "{args:?}");
    }
    assert!(!c.repo.join(".claude").exists());
}

#[test]
fn save_repo_refuses_every_spelling_of_a_user_type() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    for ty in ["User", "USER", " user", "user #x", "user\n", "users"] {
        let p = c.save_repo(&[("type", ty)]);
        assert_eq!(p.code, 1, "{ty:?}: {}", p.stderr_text());
        assert!(!c.repo.join(".claude").exists(), "{ty:?}");
    }
}

#[test]
fn save_repo_refuses_a_bad_slug() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    for slug in ["Probe", "pröbe", "a/b", ".hidden", "../x", "a_b", "a--b"] {
        let p = c.save_repo(&[("slug", slug)]);
        assert_eq!(p.code, 1, "{slug:?}: {}", p.stderr_text());
        assert!(p.stderr_text().contains("slug must be"), "{slug:?}");
        assert!(!c.repo.join(".claude").exists(), "{slug:?}");
    }
}

#[test]
fn save_without_a_slug_derives_it_from_the_name() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo_unslugged("Eval Probe: Notes & Tips!");
    let note = ".claude/memory/project-eval-probe-notes-tips.md";
    assert_eq!(
        (p.code, p.stdout_text(), p.stderr_text()),
        (
            0,
            format!("created {note} in {}\n", c.repo.display()),
            String::new()
        )
    );
    let n = notes::parse_note(&c.repo.join(note)).expect("note");
    assert_eq!(n.name, "Eval Probe: Notes & Tips!");
}

#[test]
fn save_without_a_slug_works_for_an_agent_note_too() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.run(&[
        "save",
        "--agent",
        "scout",
        "--type",
        "feedback",
        "--name",
        "Keep It Short",
        "--description",
        "Keep it short",
        "--body",
        "Short.",
    ]);
    assert_eq!(p.code, 0, "{}", p.stderr_text());
    assert!(
        c.repo
            .join(".claude/agent-memory/anthology-scout/feedback-keep-it-short.md")
            .is_file()
    );
}

#[test]
fn a_derived_slug_turns_runs_of_other_characters_into_one_dash() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    // Non-ASCII letters are "other characters"; the edges lose their dashes.
    let p = c.save_repo_unslugged("  --Café  Résumé__2 (draft)--  ");
    assert_eq!(p.code, 0, "{}", p.stderr_text());
    assert!(
        c.repo
            .join(".claude/memory/project-caf-r-sum-2-draft.md")
            .is_file(),
        "{}",
        p.stdout_text()
    );
}

#[test]
fn a_derived_slug_is_cut_at_60_characters_without_a_trailing_dash() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    // Twelve words of "word-" are 60 characters ending in a dash: the dash is trimmed.
    let name = ["word"; 20].join(" ");
    let p = c.save_repo_unslugged(&name);
    assert_eq!(p.code, 0, "{}", p.stderr_text());
    let cut = ["word"; 12].join("-");
    assert_eq!(cut.len(), 59);
    assert!(
        c.repo
            .join(format!(".claude/memory/project-{cut}.md"))
            .is_file(),
        "{}",
        p.stdout_text()
    );
}

#[test]
fn a_name_with_nothing_to_derive_from_asks_for_a_slug() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    for name in ["日本語 !!!", "?!", "é"] {
        let p = c.save_repo_unslugged(name);
        assert_eq!(p.code, 1, "{name:?}");
        assert_eq!(p.stdout_text(), "", "{name:?}");
        assert_eq!(
            p.stderr_text(),
            "anthology-mem: cannot derive a slug from the name (it has no ASCII letters or \
             digits); pass --slug\n",
            "{name:?}"
        );
        assert!(!c.repo.join(".claude").exists(), "{name:?}");
    }
}

#[test]
fn an_explicit_slug_wins_over_the_name() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo(&[("name", "Something else entirely")]);
    assert_eq!(p.code, 0, "{}", p.stderr_text());
    assert!(c.repo.join(REPO_NOTE).is_file());
    assert!(
        !c.repo
            .join(".claude/memory/project-something-else-entirely.md")
            .exists()
    );
}

#[test]
fn an_explicit_empty_slug_is_still_refused_not_derived() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = c.save_repo(&[("slug", "")]);
    assert_eq!(p.code, 1);
    assert!(
        p.stderr_text().contains("slug must be"),
        "{}",
        p.stderr_text()
    );
    assert!(!c.repo.join(".claude").exists());
}

#[test]
fn a_name_holding_an_email_address_is_refused_without_a_slug_too() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    for name in ["Contact ops@acme-corp.io", "support@acme-corp.io"] {
        let p = c.save_repo_unslugged(name);
        assert_eq!(p.code, 1, "{name:?}");
        assert!(p.stderr_text().contains("email"), "{}", p.stderr_text());
        assert!(!p.stderr_text().contains("acme-corp"), "{name:?}");
        assert!(!c.repo.join(".claude").exists(), "{name:?}");
    }
}

#[test]
fn save_help_says_what_is_required_and_that_the_slug_defaults_from_the_name() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let p = ok(c.run(&["save", "--help"]));
    let text = p
        .stdout_text()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    // In the usage line, an optional argument is bracketed and a required one is not.
    assert!(text.contains("[--slug SLUG]"), "{text}");
    for required in ["--type TYPE", "--name NAME", "--description DESCRIPTION"] {
        assert!(text.contains(required), "{required}: {text}");
        assert!(
            !text.contains(&format!("[{required}]")),
            "{required}: {text}"
        );
    }
    assert!(
        text.contains("Required: --type, --name, --description"),
        "{text}"
    );
    assert!(
        text.contains("--slug is optional: it defaults to the --name"),
        "{text}"
    );
}

#[test]
fn reindex_all_never_prints_a_folder_name_from_disk() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    ok(c.save_agent());
    let agents = c.repo.join(".claude/agent-memory");
    let evil = "anthology-evil\u{1b}[31m\nreindexed fake";
    let note = "---\nname: x\ndescription: d\nmetadata:\n  type: project\n---\n\nb\n";
    fs::create_dir(agents.join(evil)).expect("mkdir");
    fs::write(agents.join(evil).join("project-x.md"), note).expect("write");
    // A symlinked folder with such a name is neither followed nor printed.
    let elsewhere = c.case.tmp.join("elsewhere");
    fs::create_dir(&elsewhere).expect("mkdir");
    fs::write(elsewhere.join("project-x.md"), note).expect("write");
    symlink(&elsewhere, agents.join("anthology-\u{1b}link")).expect("symlink");
    let p = ok(c.run(&["reindex", "--all"]));
    for text in [p.stdout_text(), p.stderr_text()] {
        assert!(
            !text.contains('\u{1b}') && !text.contains("fake"),
            "{text:?}"
        );
    }
    assert!(!agents.join(evil).join("MEMORY.md").exists());
    assert!(!elsewhere.join("MEMORY.md").exists());
}

#[test]
fn reindex_refuses_a_symlinked_roster_folder_by_its_fixed_name() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    let elsewhere = c.case.tmp.join("elsewhere");
    fs::create_dir(&elsewhere).expect("mkdir");
    fs::create_dir_all(c.repo.join(".claude/agent-memory")).expect("mkdir");
    symlink(
        &elsewhere,
        c.repo.join(".claude/agent-memory/anthology-scout"),
    )
    .expect("symlink");
    let p = c.run(&["reindex", "--all"]);
    assert_eq!(p.code, 1);
    assert!(
        p.stderr_text()
            .contains(".claude/agent-memory/anthology-scout is a symlink"),
        "{}",
        p.stderr_text()
    );
}

#[test]
fn repo_commands_refuse_a_repo_that_is_the_home_folder() {
    if !needs_git() {
        return;
    }
    let c = Case::new();
    c.case.git(&c.case.home, &["init", "-q"]);
    let home = &c.case.home;
    let p = run_mem(
        &c.case.env,
        home,
        &[
            "save",
            "--repo",
            "--type",
            "project",
            "--slug",
            "x",
            "--name",
            "n",
            "--description",
            "d",
            "--body",
            "b",
        ],
    );
    assert_eq!(p.code, 1);
    assert!(
        p.stderr_text().contains("home folder"),
        "{}",
        p.stderr_text()
    );
    for flag in ["--repo", "--all"] {
        let p = run_mem(&c.case.env, home, &["reindex", flag]);
        assert_eq!(p.code, 1, "{flag}");
        assert!(p.stderr_text().contains("home folder"), "{flag}");
    }
    assert!(!home.join(".claude/memory").exists());
    // Any other repo is fine.
    ok(c.save_repo(&[]));
}

mod approval {
    //! Repo memory only where `/anthology:setup` approved the repo; agent notes stay out of git
    //! where it did not; a git-ignored memory folder is said out loud.
    use super::*;

    const AGENT_NOTE: &str = ".claude/agent-memory/anthology-scout/feedback-terse.md";

    fn exclude(c: &Case) -> String {
        fs::read_to_string(c.repo.join(".git/info/exclude")).unwrap_or_default()
    }

    #[test]
    fn save_repo_refuses_a_repo_that_is_not_approved() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let p = c.save_repo(&[]);
        assert_eq!(p.code, 0, "{}", p.stdout_text());
        let err = p.stderr_text();
        assert!(
            err.contains("not approved") && err.contains("/anthology:setup"),
            "{err}"
        );
        // An unapproved save degrades to an agent note and stays out of git.
        assert!(
            c.repo
                .join(".claude/agent-memory/anthology-main/project-eval-probe.md")
                .is_file()
        );
        assert!(!c.repo.join(".claude/memory").exists());
        // the same save works once the repo is approved
        approve(&c.repo, &c.case.env, &RealGit).expect("approve");
        ok(c.save_repo(&[]));
    }

    #[test]
    fn reindex_repo_and_all_refuse_a_repo_that_is_not_approved() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        fs::create_dir_all(c.repo.join(".claude/memory")).expect("mkdir");
        for flag in ["--repo", "--all"] {
            let p = c.run(&["reindex", flag]);
            assert_eq!(p.code, 1, "{flag}: {}", p.stdout_text());
            assert!(p.stderr_text().contains("not approved"), "{flag}");
        }
        assert!(!c.repo.join(".claude/memory/MEMORY.md").exists());
    }

    #[test]
    fn an_agent_note_in_an_unapproved_repo_is_saved_and_kept_out_of_git() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let p = ok(c.save_agent());
        let err = p.stderr_text();
        assert!(
            err.contains("not approved") && err.contains("kept out of git"),
            "{err}"
        );
        assert!(c.repo.join(AGENT_NOTE).is_file());
        assert!(c.ignored(AGENT_NOTE));
        assert!(c.ignored(".claude/agent-memory/anthology-scout/MEMORY.md"));
        c.git(&["add", "-A"]);
        let staged = c.git(&["diff", "--cached", "--name-only"]);
        assert!(
            !staged.stdout_text().contains("agent-memory"),
            "{}",
            staged.stdout_text()
        );
        // a second save adds nothing to the exclude file
        let before = exclude(&c);
        ok(c.run(&["reindex", "--agent", "scout"]));
        assert_eq!(exclude(&c), before);
        assert_eq!(before.matches("/.claude/agent-memory/").count(), 1);
    }

    #[test]
    fn the_exclusion_is_shared_with_linked_worktrees() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        fs::write(c.repo.join("README.md"), "app\n").unwrap();
        c.case.commit_all(&c.repo, "base");
        ok(c.save_agent());
        let wt = c.case.tmp.join("wt");
        c.case
            .git(&c.repo, &["worktree", "add", "-q", wt.to_str().unwrap()]);
        let wt = fs::canonicalize(wt).unwrap();
        ok(run_mem(
            &c.case.env,
            &wt,
            &[
                "save",
                "--agent",
                "scout",
                "--type",
                "feedback",
                "--slug",
                "other",
                "--name",
                "Other",
                "--description",
                "Other",
                "--body",
                "Other.",
            ],
        ));
        let out = try_git(
            &c.case.env,
            &wt,
            &[
                "check-ignore",
                "-q",
                "--",
                ".claude/agent-memory/anthology-scout/feedback-other.md",
            ],
        );
        assert_eq!(out.code, 0);
    }

    #[test]
    fn an_agent_note_in_an_approved_repo_is_not_excluded() {
        if !needs_git() {
            return;
        }
        let c = Case::new();
        let p = ok(c.save_agent());
        assert_eq!(p.stderr_text(), "");
        assert!(!c.ignored(AGENT_NOTE));
        assert!(!exclude(&c).contains("agent-memory"));
    }

    #[test]
    fn approving_the_repo_lifts_the_exclusion_and_keeps_other_lines() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        fs::write(c.repo.join(".git/info/exclude"), "my-scratch/\n").unwrap();
        ok(c.save_agent());
        assert!(c.ignored(AGENT_NOTE));
        approve(&c.repo, &c.case.env, &RealGit).expect("approve");
        assert!(!c.ignored(AGENT_NOTE));
        assert_eq!(exclude(&c), "my-scratch/\n");
    }

    #[test]
    fn a_line_the_user_wrote_stays_when_the_repo_is_approved() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        fs::write(c.repo.join(".git/info/exclude"), "/.claude/agent-memory/\n").unwrap();
        ok(c.save_agent());
        assert_eq!(exclude(&c), "/.claude/agent-memory/\n");
        approve(&c.repo, &c.case.env, &RealGit).expect("approve");
        assert_eq!(exclude(&c), "/.claude/agent-memory/\n");
    }

    #[test]
    fn a_symlinked_exclude_file_is_not_written_through_and_the_save_is_refused() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let elsewhere = c.case.tmp.join("elsewhere");
        fs::write(&elsewhere, "x\n").unwrap();
        let exclude_file = c.repo.join(".git/info/exclude");
        fs::remove_file(&exclude_file).ok();
        symlink(&elsewhere, &exclude_file).expect("symlink");
        let p = c.save_agent();
        assert_eq!(p.code, 1, "{}", p.stdout_text());
        assert!(
            p.stderr_text().contains("refusing to save")
                && p.stderr_text().contains("could not be updated"),
            "{}",
            p.stderr_text()
        );
        assert!(!p.stderr_text().contains("kept out of git"));
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "x\n");
        assert!(!c.repo.join(".claude").exists());
    }

    #[test]
    fn a_read_only_git_info_folder_refuses_the_save_and_writes_no_note() {
        if !needs_git() {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let c = Case::unapproved();
        let info = c.repo.join(".git/info");
        fs::write(info.join("exclude"), "").unwrap();
        fs::set_permissions(info.join("exclude"), fs::Permissions::from_mode(0o444)).unwrap();
        fs::set_permissions(&info, fs::Permissions::from_mode(0o555)).unwrap();
        let blocked = fs::OpenOptions::new()
            .append(true)
            .open(info.join("exclude"))
            .is_err();
        let p = c.save_agent();
        // put the modes back so the temporary folder can be removed
        fs::set_permissions(&info, fs::Permissions::from_mode(0o755)).unwrap();
        if !blocked {
            return; // running as a user the modes do not bind (root): nothing to prove here
        }
        assert_eq!(p.code, 1, "{}", p.stdout_text());
        assert!(p.stderr_text().contains("refusing to save"));
        assert!(!c.repo.join(".claude").exists());
    }

    #[test]
    fn a_tracked_note_under_the_exclusion_gets_its_own_warning() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let tracked = c.repo.join(".claude/agent-memory/anthology-scout");
        fs::create_dir_all(&tracked).unwrap();
        fs::write(tracked.join("project-old.md"), "old\n").unwrap();
        c.git(&["add", "-f", ".claude/agent-memory"]);
        let p = ok(c.save_agent());
        let err = p.stderr_text();
        assert!(err.contains("kept out of git"), "{err}");
        assert!(
            err.contains("already has files that git tracks") && err.contains("commit -a"),
            "{err}"
        );
        // the new note is ignored, the tracked one is not
        assert!(c.ignored(AGENT_NOTE));
        assert!(!c.ignored(".claude/agent-memory/anthology-scout/project-old.md"));
    }

    #[test]
    fn no_tracked_note_means_no_tracked_warning() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let p = ok(c.save_agent());
        assert!(!p.stderr_text().contains("tracks"), "{}", p.stderr_text());
    }

    #[test]
    fn approving_lifts_the_exclusion_even_when_the_root_gitattributes_is_a_symlink() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        ok(c.save_agent());
        assert!(c.ignored(AGENT_NOTE));
        let elsewhere = c.case.tmp.join("elsewhere");
        fs::write(&elsewhere, "x\n").unwrap();
        symlink(&elsewhere, c.repo.join(".gitattributes")).expect("symlink");
        assert!(approve(&c.repo, &c.case.env, &RealGit).is_err());
        assert!(!c.ignored(AGENT_NOTE));
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "x\n");
    }

    #[test]
    fn a_save_in_an_approved_repo_lifts_a_pair_left_over() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        ok(c.save_agent());
        // approved by hand (the approvals file), so approve() never lifted the pair
        let key = anthology_memory::repo::repo_key(&c.repo, &c.case.env, &RealGit);
        let file = anthology_memory::approve::approved_path(&c.case.env);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            format!(
                "{{\"repos\": {{\"{key}\": {{\"approved\": \"2026-01-01\"}}}}, \"version\": 1}}\n"
            ),
        )
        .unwrap();
        assert!(c.ignored(AGENT_NOTE));
        ok(c.run(&[
            "save",
            "--agent",
            "scout",
            "--type",
            "feedback",
            "--slug",
            "two",
            "--name",
            "Two",
            "--description",
            "Two",
            "--body",
            "Two.",
        ]));
        assert!(!c.ignored(AGENT_NOTE));
        assert!(!exclude(&c).contains("agent-memory"));
    }

    #[test]
    fn lifting_removes_only_the_marked_pair_and_keeps_the_bytes_of_other_lines() {
        if !needs_git() {
            return;
        }
        let c = Case::unapproved();
        let path = c.repo.join(".git/info/exclude");
        let note =
            "# anthology: agent notes stay out of git until /anthology:setup approves this repo";
        assert_eq!(note, anthology_memory::approve::AGENT_EXCLUDE_NOTE);
        // the user's own copy of the pattern, our pair, another user copy, a line that is not UTF-8
        let mut text = b"/.claude/agent-memory/\n".to_vec();
        text.extend_from_slice(format!("{note}\n/.claude/agent-memory/\n").as_bytes());
        text.extend_from_slice(b"/.claude/agent-memory/\n*.\xff.tmp\r\n");
        fs::write(&path, &text).unwrap();
        approve(&c.repo, &c.case.env, &RealGit).expect("approve");
        assert_eq!(
            fs::read(&path).unwrap(),
            b"/.claude/agent-memory/\n/.claude/agent-memory/\n*.\xff.tmp\r\n"
        );
    }

    #[test]
    fn a_git_ignored_repo_memory_folder_gets_a_warning() {
        if !needs_git() {
            return;
        }
        let c = Case::new();
        c.overwrite(".gitignore", ".claude\n");
        let p = ok(c.save_repo(&[]));
        let err = p.stderr_text();
        assert!(
            err.contains("git-ignored")
                && err.contains(".claude/memory")
                && err.contains("git add -f"),
            "{err}"
        );
        assert!(c.repo.join(REPO_NOTE).is_file());
    }

    #[test]
    fn a_git_ignored_agent_folder_in_an_approved_repo_gets_a_warning() {
        if !needs_git() {
            return;
        }
        let c = Case::new();
        c.overwrite(".gitignore", ".claude\n");
        let p = ok(c.save_agent());
        let err = p.stderr_text();
        assert!(
            err.contains("git-ignored") && err.contains(".claude/agent-memory/anthology-scout"),
            "{err}"
        );
    }

    #[test]
    fn a_folder_git_does_not_ignore_gets_no_warning() {
        if !needs_git() {
            return;
        }
        let c = Case::new();
        c.overwrite(".gitignore", "target/\n");
        let p = ok(c.save_repo(&[]));
        assert_eq!(p.stderr_text(), "");
    }
}
