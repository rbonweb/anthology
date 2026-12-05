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
    let (path, branch) = create(&env, dir.path(), RUN, 1, "main").unwrap();
    assert_eq!(branch, format!("helper/{RUN}-a1"));
    assert_eq!(
        path,
        dir.path()
            .join(format!(".claude/worktrees/helper-{RUN}-a1"))
    );
    assert_eq!(
        std::fs::read_to_string(path.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(git(dir.path(), &["branch", "--list", &branch]).contains(&branch));

    discard(&env, dir.path(), &path, &branch).unwrap();
    assert!(!path.exists());
    assert_eq!(git(dir.path(), &["branch", "--list", &branch]).trim(), "");
    assert!(!git(dir.path(), &["worktree", "list"]).contains("helper-"));
}

#[test]
fn two_attempts_get_distinct_names() {
    let (dir, env) = repo();
    let (p1, b1) = create(&env, dir.path(), RUN, 1, "main").unwrap();
    let (p2, b2) = create(&env, dir.path(), RUN, 2, "main").unwrap();
    assert_ne!(p1, p2);
    assert_ne!(b1, b2);
    assert!(p1.is_dir() && p2.is_dir());
}

#[test]
fn discard_refuses_a_branch_that_is_not_a_helper_branch() {
    let (dir, env) = repo();
    let (path, _) = create(&env, dir.path(), RUN, 1, "main").unwrap();
    assert!(discard(&env, dir.path(), &path, "main").is_err());
    assert!(path.is_dir());
    assert!(git(dir.path(), &["branch", "--list", "main"]).contains("main"));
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
}
