//! Worktrees for helper jobs: one branch and one folder per attempt, removed together.

use std::path::Path;
use std::process::Command;

use anthology_core::Env;
use anthology_helper::worktree::{create, discard, new_run_id};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A repo with one commit on `main`, and an `Env` that finds git.
fn repo() -> (tempfile::TempDir, Env) {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.email", "dev@example.test"]);
    git(dir.path(), &["config", "user.name", "Dev"]);
    std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    git(dir.path(), &["add", "a.txt"]);
    git(dir.path(), &["commit", "-q", "-m", "first"]);
    let env = Env::default()
        .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
        .with("HOME", "/nonexistent");
    (dir, env)
}

const RUN: &str = "20261205T010203-7-abcd";

#[test]
fn create_makes_the_branch_and_folder_and_discard_removes_both() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    assert_eq!(wt.branch, format!("helper/{RUN}-a1"));
    assert_eq!(
        wt.path,
        dir.path()
            .join(format!(".claude/worktrees/helper-{RUN}-a1"))
    );
    assert_eq!(
        std::fs::read_to_string(wt.path.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(git(dir.path(), &["branch", "--list", &wt.branch]).contains(&wt.branch));
    // The git directory lies outside the folder, and the base is the resolved sha.
    let admin = dir
        .path()
        .join(format!(".git/worktrees/helper-{RUN}-a1"))
        .canonicalize()
        .unwrap();
    assert_eq!(wt.git_dir, admin);
    assert_eq!(wt.base_sha, git(dir.path(), &["rev-parse", "main"]).trim());

    discard(&env, dir.path(), &wt.path, &wt.branch).unwrap();
    assert!(!wt.path.exists());
    assert_eq!(
        git(dir.path(), &["branch", "--list", &wt.branch]).trim(),
        ""
    );
    assert!(!git(dir.path(), &["worktree", "list"]).contains("helper-"));
}

#[test]
fn two_attempts_get_distinct_names() {
    let (dir, env) = repo();
    let w1 = create(&env, dir.path(), RUN, 1, "main").unwrap();
    let w2 = create(&env, dir.path(), RUN, 2, "main").unwrap();
    assert_ne!(w1.path, w2.path);
    assert_ne!(w1.branch, w2.branch);
    assert_ne!(w1.git_dir, w2.git_dir);
    assert!(w1.path.is_dir() && w2.path.is_dir());
}

#[test]
fn create_refuses_a_run_id_or_base_that_could_mean_something_else() {
    let (dir, env) = repo();
    for id in [
        "../x",
        "20261205T010203-7-abcd/../x",
        "20261205T010203-7-abcg",
        "20261205T010203-x-abcd",
        "2026120T0102030-7-abcd",
        "",
    ] {
        assert!(create(&env, dir.path(), id, 1, "main").is_err(), "{id}");
    }
    for base in ["--detach", "-b", "", "no-such-branch", "main two"] {
        assert!(create(&env, dir.path(), RUN, 1, base).is_err(), "{base}");
    }
    assert!(!dir.path().join(".claude/worktrees").exists());
    // `HEAD` and a branch name both resolve.
    let wt = create(&env, dir.path(), RUN, 1, "HEAD").unwrap();
    assert_eq!(wt.base_sha, git(dir.path(), &["rev-parse", "HEAD"]).trim());
}

#[test]
fn discard_refuses_a_branch_that_is_not_a_helper_branch() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    assert!(discard(&env, dir.path(), &wt.path, "main").is_err());
    assert!(wt.path.is_dir());
    assert!(git(dir.path(), &["branch", "--list", "main"]).contains("main"));
}

#[test]
fn discard_refuses_a_folder_or_branch_that_git_does_not_pair() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    // The repo itself, and a folder that is no helper worktree.
    assert!(discard(&env, dir.path(), dir.path(), &wt.branch).is_err());
    let other = dir.path().join(".claude/worktrees/helper-other");
    std::fs::create_dir_all(&other).unwrap();
    assert!(discard(&env, dir.path(), &other, &wt.branch).is_err());
    assert!(other.is_dir());
    // A helper folder with another helper branch.
    git(dir.path(), &["branch", "helper/other", "main"]);
    assert!(discard(&env, dir.path(), &wt.path, "helper/other").is_err());
    assert!(wt.path.is_dir());
    assert!(git(dir.path(), &["branch", "--list", "helper/other"]).contains("helper/other"));
}

#[test]
fn discard_removes_a_folder_whose_git_file_the_worker_rewrote() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    std::fs::write(wt.path.join(".git"), "gitdir: ./evil\n").unwrap();
    std::fs::write(wt.path.join("junk.txt"), "x\n").unwrap();
    discard(&env, dir.path(), &wt.path, &wt.branch).unwrap();
    assert!(!wt.path.exists());
    assert_eq!(
        git(dir.path(), &["branch", "--list", &wt.branch]).trim(),
        ""
    );
    assert!(!git(dir.path(), &["worktree", "list"]).contains("helper-"));
}

fn admin_dir(repo: &Path, attempt: u32) -> std::path::PathBuf {
    repo.join(format!(".git/worktrees/helper-{RUN}-a{attempt}"))
}

#[test]
fn discard_drops_only_its_own_entry_when_git_refuses() {
    let (dir, env) = repo();
    let mine = create(&env, dir.path(), RUN, 1, "main").unwrap();
    let other = create(&env, dir.path(), RUN, 2, "main").unwrap();
    // Another worktree whose folder is gone: prunable, and not ours to touch.
    std::fs::remove_dir_all(&other.path).unwrap();
    // A rewritten `.git` file makes `git worktree remove` refuse.
    std::fs::write(mine.path.join(".git"), "gitdir: ./evil\n").unwrap();

    discard(&env, dir.path(), &mine.path, &mine.branch).unwrap();
    assert!(!mine.path.exists());
    assert!(!admin_dir(dir.path(), 1).exists());
    assert!(
        admin_dir(dir.path(), 2).is_dir(),
        "the other entry was pruned"
    );
    assert!(git(dir.path(), &["worktree", "list"]).contains("helper-20261205T010203-7-abcd-a2"));
    assert_eq!(
        git(dir.path(), &["branch", "--list", &mine.branch]).trim(),
        ""
    );
    assert!(git(dir.path(), &["branch", "--list", &other.branch]).contains(&other.branch));
}

#[test]
fn discard_of_a_missing_folder_still_removes_its_branch_and_entry() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    std::fs::remove_dir_all(&wt.path).unwrap();
    discard(&env, dir.path(), &wt.path, &wt.branch).unwrap();
    assert!(!admin_dir(dir.path(), 1).exists());
    assert_eq!(
        git(dir.path(), &["branch", "--list", &wt.branch]).trim(),
        ""
    );
    assert!(!git(dir.path(), &["worktree", "list"]).contains("helper-"));
}

#[test]
fn discard_works_when_the_claude_folder_is_a_link() {
    let (dir, env) = repo();
    std::fs::create_dir(dir.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink(dir.path().join("elsewhere"), dir.path().join(".claude")).unwrap();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    discard(&env, dir.path(), &wt.path, &wt.branch).unwrap();
    assert!(!wt.path.exists());
}

#[test]
fn discard_refuses_a_link_named_like_a_helper_folder() {
    let (dir, env) = repo();
    let wt = create(&env, dir.path(), RUN, 1, "main").unwrap();
    let link = dir.path().join(".claude/worktrees/helper-link");
    std::os::unix::fs::symlink(&wt.path, &link).unwrap();
    assert!(discard(&env, dir.path(), &link, &wt.branch).is_err());
    assert!(wt.path.is_dir());
}

#[test]
fn a_run_id_reads_date_time_pid_and_four_hex_digits() {
    // 2000-02-29 01:01:01 UTC, a leap day.
    let id = new_run_id(951_786_061, 42);
    let (stamp, rest) = id.split_at(15);
    assert_eq!(stamp, "20000229T010101");
    let (pid, hex) = rest.strip_prefix('-').unwrap().split_once('-').unwrap();
    assert_eq!(pid, "42");
    assert_eq!(hex.len(), 4);
    assert!(hex.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_eq!(new_run_id(0, 1).get(..15), Some("19700101T000000"));
    // What `new_run_id` makes, `create` accepts.
    let (dir, env) = repo();
    assert!(create(&env, dir.path(), &new_run_id(1_796_000_000, 99), 1, "main").is_ok());
}
