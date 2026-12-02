//! The generated `MEMORY.md` indexes merge without a conflict once the repo carries Anthology's
//! `merge=union` rules. Each test builds a throw-away git repo, lets two "agents" on two branches
//! save one note each (the real `save_note`, so the real index file), and merges the branches
//! with the real git.
//!
//! Without the rule both branches add a line at the same place and git stops with a conflict,
//! including the add/add case where the index did not exist on the base. With the rule git keeps
//! both lines.
//!
//! The rule comes two ways: setup's lines in the root `.gitattributes`, and the one line `save`
//! and `reindex` keep in a `.gitattributes` beside each index they write. The folder rule needs no
//! setup and travels with the notes an agent commits, so a repo that never committed setup's
//! change merges cleanly too. The root-rule cases strip the folder rule to test the root alone.

use std::fs;
use std::path::{Path, PathBuf};

use anthology_core::git::RealGit;
use anthology_memory::approve::{FOLDER_UNION_LINE, UNION_LINES, approve, ensure_union_attrs};
use anthology_memory::save::save_note;
use anthology_testkit::mem::{MemCase, needs_git, try_git};
use anthology_testkit::run::Output;

const AGENT_INDEX: &str = ".claude/agent-memory/anthology-implementer/MEMORY.md";
const AGENT_ATTRS: &str = ".claude/agent-memory/anthology-implementer/.gitattributes";
const REPO_INDEX: &str = ".claude/memory/MEMORY.md";
const REPO_ATTRS: &str = ".claude/memory/.gitattributes";

/// How the rule gets into the repo.
#[derive(Clone, Copy, PartialEq)]
enum Rule {
    /// Not at all: every save's folder rule is removed, as an older `save` never wrote one.
    None,
    /// Setup's root rule, added and committed on the base commit; no folder rule.
    Committed,
    /// Setup's root rule in the merging checkout's working tree only, never committed; no folder
    /// rule.
    WorkingTreeOnly,
    /// Only the folder rule each save writes: no setup at all.
    Saved,
    /// An index committed on the base by an older `save` (no folder rule), then each branch saves
    /// with this one: a repo from before the fix.
    SavedAfterUpgrade,
}

/// Removes the folder rule `save` wrote, as an older `save` would have left the folder.
fn strip_folder_rule(root: &Path) {
    let attrs = root.join(AGENT_ATTRS);
    if attrs.exists() {
        fs::remove_file(attrs).unwrap();
    }
}

fn save(case: &MemCase, root: &Path, slug: &str) {
    save_note(
        root,
        "implementer",
        "project",
        slug,
        &format!("Note {slug}"),
        &format!("About {slug}"),
        "Body.",
        false,
        None,
        &case.env,
    )
    .unwrap_or_else(|e| panic!("save {slug}: {e:?}"));
}

/// Two branches off one base each save one agent note; then `one` merges `two`. `base_note`: the
/// base already holds a note, so the index exists and both sides modify it (otherwise both add
/// it). Returns the repo and git's answer to the merge.
fn merge_two_agents(case: &MemCase, rule: Rule, base_note: bool) -> (PathBuf, Output) {
    let root = case.make_repo("repo", None);
    case.git(&root, &["checkout", "-q", "-b", "base"]);
    fs::write(root.join("README.md"), "app\n").unwrap();
    if rule == Rule::Committed {
        assert!(ensure_union_attrs(&root).expect("attrs"));
    }
    // Every case but the two save cases tests a repo with no folder rule.
    let strip = !matches!(rule, Rule::Saved | Rule::SavedAfterUpgrade);
    if base_note {
        save(case, &root, "base-note");
        if strip || rule == Rule::SavedAfterUpgrade {
            strip_folder_rule(&root);
        }
    }
    case.commit_all(&root, "base");
    for (branch, from) in [("one", "base"), ("two", "base")] {
        case.git(&root, &["checkout", "-q", from]);
        case.git(&root, &["checkout", "-q", "-b", branch]);
        save(case, &root, &format!("note-{branch}"));
        if strip {
            strip_folder_rule(&root);
        }
        case.commit_all(&root, branch);
    }
    case.git(&root, &["checkout", "-q", "one"]);
    if rule == Rule::WorkingTreeOnly {
        assert!(ensure_union_attrs(&root).expect("attrs"));
    }
    let merged = try_git(&case.env, &root, &["merge", "--no-edit", "two"]);
    (root, merged)
}

fn assert_conflict(merged: &Output) {
    let text = format!("{}{}", merged.stdout_text(), merged.stderr_text());
    assert_ne!(merged.code, 0, "{text}");
    assert!(
        text.contains("CONFLICT") && text.contains("MEMORY.md"),
        "{text}"
    );
}

fn assert_both_lines_kept(root: &Path, merged: &Output) {
    let text = format!("{}{}", merged.stdout_text(), merged.stderr_text());
    assert_eq!(merged.code, 0, "{text}");
    let index = fs::read_to_string(root.join(AGENT_INDEX)).unwrap();
    assert!(
        !index.contains("<<<<<<<") && !index.contains(">>>>>>>"),
        "{index}"
    );
    for slug in ["note-one", "note-two"] {
        assert_eq!(
            index.matches(&format!("(project-{slug}.md)")).count(),
            1,
            "{slug} once in\n{index}"
        );
    }
}

#[test]
fn without_the_rule_two_agents_adding_the_index_conflict_add_add() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (_, merged) = merge_two_agents(&case, Rule::None, false);
    assert_conflict(&merged);
}

#[test]
fn without_the_rule_two_agents_adding_a_line_conflict_modify_modify() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (_, merged) = merge_two_agents(&case, Rule::None, true);
    assert_conflict(&merged);
}

#[test]
fn with_the_rule_committed_two_agents_adding_the_index_merge_add_add() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::Committed, false);
    assert_both_lines_kept(&root, &merged);
}

#[test]
fn with_the_rule_committed_two_agents_adding_a_line_merge_modify_modify() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::Committed, true);
    assert_both_lines_kept(&root, &merged);
    let index = fs::read_to_string(root.join(AGENT_INDEX)).unwrap();
    assert_eq!(
        index.matches("(project-base-note.md)").count(),
        1,
        "{index}"
    );
}

#[test]
fn a_rule_only_in_the_merging_working_tree_is_enough() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::WorkingTreeOnly, true);
    assert_both_lines_kept(&root, &merged);
}

#[test]
fn with_no_setup_two_agents_saving_merge_add_add() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::Saved, false);
    assert_both_lines_kept(&root, &merged);
    assert!(!root.join(".gitattributes").exists());
}

#[test]
fn with_no_setup_two_agents_saving_merge_modify_modify() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::Saved, true);
    assert_both_lines_kept(&root, &merged);
}

#[test]
fn a_repo_from_before_the_fix_merges_once_both_branches_saved() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let (root, merged) = merge_two_agents(&case, Rule::SavedAfterUpgrade, true);
    assert_both_lines_kept(&root, &merged);
    assert_eq!(
        fs::read_to_string(root.join(AGENT_ATTRS)).unwrap(),
        format!("{FOLDER_UNION_LINE}\n")
    );
}

mod folder_rule {
    //! `save` and `reindex` keep `MEMORY.md merge=union` in a `.gitattributes` beside the index.
    use super::*;
    use anthology_memory::save::{ReindexTarget, SaveDeps, reindex, save_repo_note_with};

    fn merge_attr(case: &MemCase, root: &Path, path: &str) -> String {
        let out = case.git(root, &["check-attr", "merge", "--", path]);
        out.stdout_text().trim_end().to_string()
    }

    #[test]
    fn an_agent_save_writes_a_rule_git_applies_to_its_index_only() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        save(&case, &root, "a");
        assert_eq!(
            fs::read_to_string(root.join(AGENT_ATTRS)).unwrap(),
            "MEMORY.md merge=union\n"
        );
        assert!(merge_attr(&case, &root, AGENT_INDEX).ends_with("merge: union"));
        let note = ".claude/agent-memory/anthology-implementer/project-a.md";
        assert!(merge_attr(&case, &root, note).ends_with("merge: unspecified"));
    }

    #[test]
    fn a_repo_save_writes_the_rule_beside_the_repo_index() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        save_repo_note_with(
            &root,
            "project",
            "r",
            "Note r",
            "About r",
            "Body.",
            false,
            None,
            &case.env,
            &SaveDeps::default(),
        )
        .expect("save --repo");
        assert!(root.join(REPO_ATTRS).is_file());
        assert!(merge_attr(&case, &root, REPO_INDEX).ends_with("merge: union"));
    }

    #[test]
    fn an_existing_file_is_kept_and_the_rule_added_once() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        let dir = root.join(".claude/agent-memory/anthology-implementer");
        fs::create_dir_all(&dir).unwrap();
        fs::write(root.join(AGENT_ATTRS), "*.png binary").unwrap();
        save(&case, &root, "a");
        save(&case, &root, "b");
        assert_eq!(
            fs::read_to_string(root.join(AGENT_ATTRS)).unwrap(),
            "*.png binary\nMEMORY.md merge=union\n"
        );
    }

    #[test]
    fn a_symlinked_file_is_not_written_through_and_the_save_still_works() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        let dir = root.join(".claude/agent-memory/anthology-implementer");
        fs::create_dir_all(&dir).unwrap();
        let elsewhere = case.tmp.join("elsewhere");
        fs::write(&elsewhere, "x\n").unwrap();
        std::os::unix::fs::symlink(&elsewhere, root.join(AGENT_ATTRS)).unwrap();
        save(&case, &root, "a");
        assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "x\n");
        assert!(dir.join("project-a.md").is_file());
    }

    #[test]
    fn reindex_writes_the_rule_too() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        save(&case, &root, "a");
        strip_folder_rule(&root);
        reindex(&root, ReindexTarget::All, &SaveDeps::default()).expect("reindex");
        assert!(root.join(AGENT_ATTRS).is_file());
    }
}

mod hint {
    //! Session start tells the user, in one line, when the repo is approved for memory but HEAD's
    //! `.gitattributes` lacks the union rule (never written, or written and not committed), because
    //! a worktree branched from HEAD then has no rule. It writes nothing.
    use super::*;
    use anthology_memory::sync::{self, SyncDeps};

    fn hints(case: &MemCase, root: &Path) -> Vec<String> {
        let (_, msgs) = sync::run(root, &case.env, &SyncDeps::default());
        msgs.into_iter()
            .filter(|m| m.contains("union-merge"))
            .collect()
    }

    /// An approved repo with one commit (`approve` has written `.gitattributes`, not committed).
    fn approved(case: &MemCase) -> PathBuf {
        let root = case.make_repo("repo", None);
        fs::write(root.join("README.md"), "app\n").unwrap();
        case.git(&root, &["add", "README.md"]);
        case.git(&root, &["commit", "-q", "-m", "base"]);
        approve(&root, &case.env, &RealGit).expect("approve");
        root
    }

    #[test]
    fn a_rule_written_but_not_committed_gets_a_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        let h = hints(&case, &root);
        assert_eq!(h.len(), 1, "{h:?}");
        assert!(h[0].contains("/anthology:setup") && h[0].contains("commit .gitattributes"));
        assert!(!h[0].contains('\n') && h[0].len() < 160, "{}", h[0]);
    }

    #[test]
    fn no_rule_at_all_gets_a_hint_and_no_file_is_written() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        fs::remove_file(root.join(".gitattributes")).unwrap();
        assert_eq!(hints(&case, &root).len(), 1);
        // the hint is all it does: it never writes the rule itself
        assert!(!root.join(".gitattributes").exists());
    }

    #[test]
    fn a_committed_rule_gets_no_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        case.git(&root, &["add", ".gitattributes"]);
        case.git(&root, &["commit", "-q", "-m", "union rule"]);
        assert_eq!(hints(&case, &root), Vec::<String>::new());
    }

    #[test]
    fn a_committed_file_with_only_one_of_the_rules_gets_a_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        fs::write(root.join(".gitattributes"), format!("{}\n", UNION_LINES[0])).unwrap();
        case.git(&root, &["add", ".gitattributes"]);
        case.git(&root, &["commit", "-q", "-m", "half"]);
        assert_eq!(hints(&case, &root).len(), 1);
    }

    #[test]
    fn a_rule_in_spacing_other_than_ours_counts() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        fs::write(
            root.join(".gitattributes"),
            ".claude/memory/MEMORY.md   merge=union\n.claude/agent-memory/*/MEMORY.md\tmerge=union\n",
        )
        .unwrap();
        case.git(&root, &["add", ".gitattributes"]);
        case.git(&root, &["commit", "-q", "-m", "spaced"]);
        assert_eq!(hints(&case, &root), Vec::<String>::new());
    }

    #[test]
    fn committed_folder_rules_for_every_index_get_no_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        fs::remove_file(root.join(".gitattributes")).unwrap();
        save(&case, &root, "a");
        case.commit_all(&root, "notes");
        assert_eq!(hints(&case, &root), Vec::<String>::new());
    }

    #[test]
    fn a_committed_index_without_its_folder_rule_gets_a_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = approved(&case);
        fs::remove_file(root.join(".gitattributes")).unwrap();
        save(&case, &root, "a");
        strip_folder_rule(&root);
        case.commit_all(&root, "notes");
        assert_eq!(hints(&case, &root).len(), 1);
    }

    #[test]
    fn a_repo_with_no_commit_yet_gets_no_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        approve(&root, &case.env, &RealGit).expect("approve");
        assert_eq!(hints(&case, &root), Vec::<String>::new());
    }

    #[test]
    fn an_unapproved_repo_gets_no_union_hint() {
        if !needs_git() {
            return;
        }
        let case = MemCase::new();
        let root = case.make_repo("repo", None);
        fs::write(root.join("README.md"), "app\n").unwrap();
        case.commit_all(&root, "base");
        fs::create_dir_all(root.join(".claude/memory")).unwrap();
        assert_eq!(hints(&case, &root), Vec::<String>::new());
    }
}

mod plan {
    //! `plan_union_attrs` says what `ensure_union_attrs` would add, and writes nothing.
    use super::*;
    use anthology_memory::approve::plan_union_attrs;

    fn dir(case: &MemCase) -> PathBuf {
        let root = case.tmp.join("plain");
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn a_missing_file_needs_both_lines_and_stays_missing() {
        let case = MemCase::new();
        let root = dir(&case);
        let plan = plan_union_attrs(&root).expect("plan");
        assert_eq!(plan.path, root.join(".gitattributes"));
        assert_eq!(plan.missing, UNION_LINES);
        assert_eq!(
            plan.updated(),
            format!("{}\n{}\n", UNION_LINES[0], UNION_LINES[1])
        );
        assert!(!root.join(".gitattributes").exists());
    }

    #[test]
    fn the_updated_text_is_what_ensure_writes() {
        let case = MemCase::new();
        let root = dir(&case);
        fs::write(root.join(".gitattributes"), "*.png binary\n# keep   me").unwrap();
        let plan = plan_union_attrs(&root).expect("plan");
        let want = plan.updated();
        assert!(ensure_union_attrs(&root).expect("attrs"));
        assert_eq!(
            fs::read_to_string(root.join(".gitattributes")).unwrap(),
            want
        );
        assert!(want.starts_with("*.png binary\n# keep   me\n"), "{want}");
    }

    #[test]
    fn nothing_is_missing_when_the_rules_are_there_in_any_spacing() {
        let case = MemCase::new();
        let root = dir(&case);
        fs::write(
            root.join(".gitattributes"),
            ".claude/memory/MEMORY.md   merge=union\n.claude/agent-memory/*/MEMORY.md\tmerge=union\n",
        )
        .unwrap();
        let plan = plan_union_attrs(&root).expect("plan");
        assert!(plan.missing.is_empty());
        assert_eq!(plan.updated(), plan.existing);
    }

    #[test]
    fn a_symlinked_file_is_refused() {
        let case = MemCase::new();
        let root = dir(&case);
        fs::write(root.join("elsewhere"), "x").unwrap();
        std::os::unix::fs::symlink(root.join("elsewhere"), root.join(".gitattributes")).unwrap();
        assert!(plan_union_attrs(&root).is_err());
    }
}

#[test]
fn approve_writes_rules_that_git_matches_to_both_index_paths() {
    if !needs_git() {
        return;
    }
    let case = MemCase::new();
    let root = case.make_repo("repo", None);
    approve(&root, &case.env, &RealGit).expect("approve");
    assert_eq!(UNION_LINES.len(), 2);
    for path in [REPO_INDEX, AGENT_INDEX] {
        let out = case.git(&root, &["check-attr", "merge", "--", path]);
        assert!(
            out.stdout_text().trim_end().ends_with("merge: union"),
            "{path}: {}",
            out.stdout_text()
        );
    }
}
