//! The commit: the title comes from the spec, and the staged diff and the title pass the
//! attribution, privacy and secret checks in-process before git commits anything.
//!
//! Fixtures are assembled at run time: no attribution text, secret or home path sits in this file.

use std::path::Path;
use std::process::Command;

use anthology_core::Env;
use anthology_helper::commit::{CommitRefusal, commit, commit_title};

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

struct Fixture {
    repo: tempfile::TempDir,
    home: tempfile::TempDir,
    env: Env,
}

/// A repo with one commit, an identity in its own config, and an `Env` whose `HOME` is another
/// folder.
fn fixture() -> Fixture {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    git(repo.path(), &["config", "user.email", "dev@example.test"]);
    git(repo.path(), &["config", "user.name", "Dev"]);
    std::fs::write(repo.path().join("a.txt"), "one\n").unwrap();
    git(repo.path(), &["add", "a.txt"]);
    git(repo.path(), &["commit", "-q", "-m", "first"]);
    let env = Env::default()
        .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
        .with_os("HOME", home.path());
    Fixture { repo, home, env }
}

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

fn staged(dir: &Path) -> String {
    git(dir, &["diff", "--cached", "--name-only"])
}

#[test]
fn the_title_comes_from_the_heading() {
    assert_eq!(
        commit_title("intro\n\n# Add the parser\n\nbody\n# Later heading\n").as_deref(),
        Some("Add the parser")
    );
    // No heading: the first line that holds text.
    assert_eq!(
        commit_title("\n  \n  Fix the build  \nmore\n").as_deref(),
        Some("Fix the build")
    );
    assert_eq!(commit_title(""), None);
    assert_eq!(commit_title(" \n\t\n"), None);
    // Cut to 72 characters, not bytes.
    let long = format!("# {}", "é".repeat(100));
    assert_eq!(commit_title(&long).unwrap().chars().count(), 72);
}

#[test]
fn an_attribution_title_is_refused() {
    let fx = fixture();
    std::fs::write(fx.repo.path().join("b.txt"), "two\n").unwrap();
    let title = concat!("Generated with [Cla", "ude Code]");
    let got = commit(&fx.env, fx.repo.path(), &paths(&["b.txt"]), title);
    assert_eq!(got, Err(CommitRefusal::Attribution));
}

#[test]
fn a_secret_in_the_diff_is_refused() {
    let fx = fixture();
    let token = ["gh", "p_", &"a".repeat(36)].concat();
    std::fs::write(fx.repo.path().join("b.txt"), format!("see {token}\n")).unwrap();
    let got = commit(&fx.env, fx.repo.path(), &paths(&["b.txt"]), "Add b");
    match got {
        Err(CommitRefusal::Secret(labels)) => assert_eq!(labels, ["github-token"]),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_home_path_in_the_diff_is_refused() {
    let fx = fixture();
    let line = format!("path = {}/project/main.rs\n", fx.home.path().display());
    std::fs::write(fx.repo.path().join("b.txt"), line).unwrap();
    let got = commit(&fx.env, fx.repo.path(), &paths(&["b.txt"]), "Add b");
    match got {
        Err(CommitRefusal::Privacy(msg)) => {
            assert!(msg.contains("home path"), "{msg}");
            assert!(msg.contains("b.txt:1"), "{msg}");
            // A finding is a kind and a place, never the matched text.
            assert!(
                !msg.contains(&fx.home.path().display().to_string()),
                "{msg}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_clean_commit_carries_only_the_repo_identity() {
    let fx = fixture();
    std::fs::write(fx.repo.path().join("b.txt"), "two\n").unwrap();
    let sha = commit(&fx.env, fx.repo.path(), &paths(&["b.txt"]), "Add b").unwrap();
    assert_eq!(sha.len(), 40, "{sha}");
    assert_eq!(sha, git(fx.repo.path(), &["rev-parse", "HEAD"]).trim());

    let email = git(fx.repo.path(), &["config", "user.email"]);
    let author = git(fx.repo.path(), &["log", "-1", "--format=%ae"]);
    let committer = git(fx.repo.path(), &["log", "-1", "--format=%ce"]);
    assert_eq!(author, email);
    assert_eq!(committer, email);
    // The message is the title and nothing else: no trailer.
    assert_eq!(
        git(fx.repo.path(), &["log", "-1", "--format=%B"]),
        "Add b\n\n"
    );
    assert_eq!(
        git(
            fx.repo.path(),
            &["show", "--name-only", "--format=", "HEAD"]
        ),
        "b.txt\n"
    );
}

#[test]
fn a_refusal_leaves_nothing_staged() {
    let fx = fixture();
    let before = git(fx.repo.path(), &["rev-parse", "HEAD"]);
    std::fs::write(fx.repo.path().join("b.txt"), "two\n").unwrap();
    let title = concat!("Generated with [Cla", "ude Code]");
    assert!(commit(&fx.env, fx.repo.path(), &paths(&["b.txt"]), title).is_err());
    assert_eq!(staged(fx.repo.path()), "");
    assert_eq!(git(fx.repo.path(), &["rev-parse", "HEAD"]), before);
    // The worker's file stays where it was.
    assert!(fx.repo.path().join("b.txt").is_file());

    // A refusal for the diff leaves nothing staged either.
    let token = ["gh", "p_", &"a".repeat(36)].concat();
    std::fs::write(fx.repo.path().join("c.txt"), format!("{token}\n")).unwrap();
    assert!(commit(&fx.env, fx.repo.path(), &paths(&["b.txt", "c.txt"]), "Add").is_err());
    assert_eq!(staged(fx.repo.path()), "");
}

#[test]
fn a_path_is_added_literally() {
    let fx = fixture();
    std::fs::write(fx.repo.path().join("x1.txt"), "one\n").unwrap();
    std::fs::write(fx.repo.path().join("x2.txt"), "two\n").unwrap();
    // `x*.txt` names no file: a glob would stage both, a literal path stages nothing.
    let got = commit(&fx.env, fx.repo.path(), &paths(&["x*.txt"]), "Add x");
    assert!(matches!(got, Err(CommitRefusal::Git(_))), "{got:?}");
    assert_eq!(staged(fx.repo.path()), "");
}
