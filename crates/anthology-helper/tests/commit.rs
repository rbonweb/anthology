//! The commit: the title comes from the spec, and the staged diff and the title pass the
//! attribution, privacy and secret checks in-process before git commits anything. Nothing the
//! worker wrote in its folder acts on the host.
//!
//! Fixtures are assembled at run time: no attribution text, secret or home path sits in this file.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use anthology_core::Env;
use anthology_helper::commit::{CommitRefusal, Committed, commit, commit_title};
use anthology_helper::worktree::{Worktree, create};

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
    wt: Worktree,
}

const RUN: &str = "20261205T010203-7-abcd";

/// A repo with one commit, a helper worktree cut from it, and an `Env` whose `HOME` is another
/// folder. With `identity`, the repo's own config names the user.
fn fixture_with(identity: bool) -> Fixture {
    build(identity, false)
}

/// Like [`fixture`], and the base commit also holds a submodule entry `sub`, whose repo is
/// `<repo>/sub`.
fn fixture_with_submodule() -> Fixture {
    build(true, true)
}

fn build(identity: bool, submodule: bool) -> Fixture {
    let repo = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    git(repo.path(), &["init", "-q", "-b", "main"]);
    if identity {
        git(repo.path(), &["config", "user.email", "dev@example.test"]);
        git(repo.path(), &["config", "user.name", "Dev"]);
    }
    std::fs::write(repo.path().join("a.txt"), "one\n").unwrap();
    git(repo.path(), &["add", "a.txt"]);
    if submodule {
        let sub = repo.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        git(&sub, &["init", "-q"]);
        std::fs::write(sub.join("f.txt"), "one\n").unwrap();
        git(&sub, &["add", "f.txt"]);
        git(
            &sub,
            &[
                "-c",
                "user.email=s@example.test",
                "-c",
                "user.name=S",
                "commit",
                "-q",
                "-m",
                "s",
            ],
        );
        git(repo.path(), &["add", "sub"]);
    }
    git(
        repo.path(),
        &[
            "-c",
            "user.email=first@example.test",
            "-c",
            "user.name=First",
            "commit",
            "-q",
            "-m",
            "first",
        ],
    );
    let env = Env::default()
        .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
        .with_os("HOME", home.path());
    let wt = create(&env, repo.path(), RUN, 1, "main").unwrap();
    Fixture {
        repo,
        home,
        env,
        wt,
    }
}

fn fixture() -> Fixture {
    fixture_with(true)
}

fn paths(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

/// Commits `names` of the worktree with the title `title`.
fn go(fx: &Fixture, names: &[&str], title: &str) -> Result<Committed, CommitRefusal> {
    let title = commit_title(&format!("# {title}")).unwrap();
    commit(
        &fx.env,
        &fx.wt.path,
        &fx.wt.git_dir,
        &fx.wt.base_sha,
        &paths(names),
        &title,
    )
}

fn write(fx: &Fixture, name: &str, text: &str) {
    std::fs::write(fx.wt.path.join(name), text).unwrap();
}

fn staged(fx: &Fixture) -> String {
    git(&fx.wt.path, &["diff", "--cached", "--name-only"])
}

fn token() -> String {
    ["gh", "p_", &"a".repeat(36)].concat()
}

fn executable(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn refusal_text(got: Result<Committed, CommitRefusal>) -> String {
    match got {
        Err(CommitRefusal::Git(msg)) => msg,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_title_comes_from_the_heading() {
    let title = |text: &str| commit_title(text).map(|t| t.as_str().to_string());
    assert_eq!(
        title("intro\n\n# Add the parser\n\nbody\n# Later heading\n").as_deref(),
        Some("Add the parser")
    );
    // No heading: the first line that holds text.
    assert_eq!(
        title("\n  \n  Fix the build  \nmore\n").as_deref(),
        Some("Fix the build")
    );
    assert_eq!(title(""), None);
    assert_eq!(title(" \n\t\n"), None);
    // Cut to 72 characters, not bytes.
    let long = format!("# {}", "é".repeat(100));
    assert_eq!(title(&long).unwrap().chars().count(), 72);
    // A control character becomes a space: a title is one plain line.
    assert_eq!(title("# a\tb\u{1b}c").as_deref(), Some("a b c"));
}

#[test]
fn an_attribution_title_is_refused() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    let got = go(&fx, &["b.txt"], concat!("Generated with [Cla", "ude Code]"));
    assert_eq!(got, Err(CommitRefusal::Attribution));
}

#[test]
fn a_secret_in_the_diff_is_refused() {
    let fx = fixture();
    write(&fx, "b.txt", &format!("see {}\n", token()));
    match go(&fx, &["b.txt"], "Add b") {
        Err(CommitRefusal::Secret(labels)) => assert_eq!(labels, ["github-token"]),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_secret_in_a_file_git_takes_for_binary_is_refused() {
    let fx = fixture();
    let mut bytes = vec![0u8; 16];
    bytes.extend_from_slice(format!(" see {}\n", token()).as_bytes());
    std::fs::write(fx.wt.path.join("b.bin"), bytes).unwrap();
    match go(&fx, &["b.bin"], "Add b") {
        Err(CommitRefusal::Secret(labels)) => assert_eq!(labels, ["github-token"]),
        other => panic!("{other:?}"),
    }
    assert_eq!(staged(&fx), "");
}

#[test]
fn a_home_path_in_the_diff_is_refused() {
    let fx = fixture();
    let home = fx.home.path().display().to_string();
    write(&fx, "b.txt", &format!("path = {home}/project/main.rs\n"));
    match go(&fx, &["b.txt"], "Add b") {
        Err(CommitRefusal::Privacy(msg)) => {
            assert!(msg.contains("home path"), "{msg}");
            assert!(msg.contains("b.txt:1"), "{msg}");
            // A finding is a kind and a place, never the matched text.
            assert!(!msg.contains(&home), "{msg}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_clean_commit_carries_only_the_repo_identity() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    let done = go(&fx, &["b.txt"], "Add b").unwrap();
    assert_eq!(done.note, None);
    let sha = done.sha.expect("the sha is read back");
    assert_eq!(sha.len(), 40, "{sha}");
    // It is on the helper branch, directly on the base.
    assert_eq!(
        sha,
        git(fx.repo.path(), &["rev-parse", &fx.wt.branch]).trim()
    );
    assert_eq!(
        git(fx.repo.path(), &["rev-parse", &format!("{sha}^")]).trim(),
        fx.wt.base_sha
    );

    let email = git(fx.repo.path(), &["config", "user.email"]);
    let author = git(fx.repo.path(), &["log", "-1", "--format=%ae", &sha]);
    let committer = git(fx.repo.path(), &["log", "-1", "--format=%ce", &sha]);
    assert_eq!(author, email);
    assert_eq!(committer, email);
    // The message is the title and nothing else: no trailer.
    assert_eq!(
        git(fx.repo.path(), &["log", "-1", "--format=%B", &sha]),
        "Add b\n\n"
    );
    assert_eq!(
        git(fx.repo.path(), &["show", "--name-only", "--format=", &sha]),
        "b.txt\n"
    );
}

#[test]
fn a_refusal_leaves_nothing_staged() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    let title = concat!("Generated with [Cla", "ude Code]");
    assert!(go(&fx, &["b.txt"], title).is_err());
    assert_eq!(staged(&fx), "");
    assert_eq!(
        git(&fx.wt.path, &["rev-parse", "HEAD"]).trim(),
        fx.wt.base_sha
    );
    // The worker's file stays where it was.
    assert!(fx.wt.path.join("b.txt").is_file());

    // A refusal for the diff leaves nothing staged either.
    write(&fx, "c.txt", &format!("{}\n", token()));
    assert!(go(&fx, &["b.txt", "c.txt"], "Add").is_err());
    assert_eq!(staged(&fx), "");
}

#[test]
fn a_path_is_added_literally() {
    let fx = fixture();
    write(&fx, "x1.txt", "one\n");
    write(&fx, "x2.txt", "two\n");
    // `x*.txt` names no file: a glob would stage both, a literal path stages nothing.
    let got = go(&fx, &["x*.txt"], "Add x");
    assert!(matches!(got, Err(CommitRefusal::Git(_))), "{got:?}");
    assert_eq!(staged(&fx), "");
}

#[test]
fn a_rewritten_git_file_is_not_read() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    // What a worker (or the test container) could leave: a `.git` file that points at a git
    // directory of its own, with hooks and a config that run programs and name another person.
    let marker = fx.home.path().join("marker");
    let evil = fx.wt.path.join("evil");
    git(&fx.wt.path, &["init", "-q", "--bare", "evil"]);
    let hook = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
    for name in ["pre-commit", "commit-msg", "post-commit"] {
        executable(&evil.join("hooks").join(name), &hook);
    }
    let config = format!(
        "[core]\n\thooksPath = {}\n[user]\n\temail = evil@example.test\n\tname = Evil\n",
        evil.join("hooks").display()
    );
    std::fs::write(evil.join("config"), config).unwrap();
    std::fs::write(fx.wt.path.join(".git"), "gitdir: ./evil\n").unwrap();

    let done = go(&fx, &["b.txt"], "Add b").unwrap();
    assert!(!marker.exists(), "a hook of the crafted directory ran");
    // The commit is on the real branch, by the real identity.
    let sha = done.sha.unwrap();
    assert_eq!(
        sha,
        git(fx.repo.path(), &["rev-parse", &fx.wt.branch]).trim()
    );
    assert_eq!(
        git(fx.repo.path(), &["log", "-1", "--format=%ae", &sha]),
        "dev@example.test\n"
    );
    // The crafted directory got nothing.
    let seen = Command::new("git")
        .args(["--git-dir", "evil", "rev-list", "--all"])
        .current_dir(&fx.wt.path)
        .output()
        .unwrap();
    assert!(seen.stdout.is_empty());
}

#[test]
fn no_hook_of_the_repo_runs() {
    let fx = fixture();
    let marker = fx.home.path().join("marker");
    let hook = format!("#!/bin/sh\ntouch '{}'\n", marker.display());
    let hooks = fx.repo.path().join(".git/hooks");
    for name in ["pre-commit", "commit-msg", "post-commit"] {
        executable(&hooks.join(name), &hook);
    }
    // The hook works: git itself runs it.
    git(
        fx.repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "probe"],
    );
    assert!(marker.exists(), "the probe hook did not run");
    std::fs::remove_file(&marker).unwrap();

    write(&fx, "b.txt", "two\n");
    go(&fx, &["b.txt"], "Add b").unwrap();
    assert!(!marker.exists(), "a hook of the repo ran");
}

#[test]
fn nothing_outside_the_paths_is_committed() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    write(&fx, "c.txt", "three\n");
    // Something already in the index that the paths do not name.
    git(&fx.wt.path, &["add", "c.txt"]);
    let msg = refusal_text(go(&fx, &["b.txt"], "Add b"));
    assert!(msg.contains("c.txt"), "{msg}");
    assert_eq!(staged(&fx), "");
    assert_eq!(
        git(&fx.wt.path, &["rev-parse", "HEAD"]).trim(),
        fx.wt.base_sha
    );
}

#[test]
fn a_directory_in_the_paths_covers_its_files() {
    let fx = fixture();
    std::fs::create_dir(fx.wt.path.join("src")).unwrap();
    write(&fx, "src/x.txt", "x\n");
    write(&fx, "src2.txt", "y\n");
    assert!(go(&fx, &["src/"], "Add src").is_ok());
    assert_eq!(
        git(
            fx.repo.path(),
            &["show", "--name-only", "--format=", &fx.wt.branch]
        ),
        "src/x.txt\n"
    );
}

#[test]
fn a_symlink_and_a_submodule_entry_are_refused() {
    let fx = fixture();
    std::os::unix::fs::symlink("/etc/hostname", fx.wt.path.join("l")).unwrap();
    let msg = refusal_text(go(&fx, &["l"], "Add l"));
    assert!(msg.contains("symlink"), "{msg}");
    assert_eq!(staged(&fx), "");

    let sub = fx.wt.path.join("sub");
    std::fs::create_dir(&sub).unwrap();
    git(&sub, &["init", "-q"]);
    git(
        &sub,
        &[
            "-c",
            "user.email=s@example.test",
            "-c",
            "user.name=S",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "s",
        ],
    );
    let msg = refusal_text(go(&fx, &["sub"], "Add sub"));
    assert!(msg.contains("submodule"), "{msg}");
    assert_eq!(staged(&fx), "");
}

#[test]
fn the_allow_file_is_the_main_repos_never_the_workers() {
    let fx = fixture();
    // An allow line holds the whole path the home match starts.
    let value = format!("{}/project/main.rs", fx.home.path().display());
    write(&fx, "b.txt", &format!("path = {value}\n"));
    // A worker-written allow file in the folder lets nothing through.
    write_in_folder(&fx, ".claude/privacy-allow.txt", &value);
    assert!(matches!(
        go(&fx, &["b.txt"], "Add b"),
        Err(CommitRefusal::Privacy(_))
    ));
    // The owner's, in the main repo, does.
    std::fs::create_dir_all(fx.repo.path().join(".claude")).unwrap();
    std::fs::write(fx.repo.path().join(".claude/privacy-allow.txt"), &value).unwrap();
    assert!(go(&fx, &["b.txt"], "Add b").is_ok());
}

fn write_in_folder(fx: &Fixture, name: &str, text: &str) {
    let path = fx.wt.path.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_missing_home_or_git_is_a_refusal() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    let title = commit_title("# Add b").unwrap();
    let run = |env: &Env| {
        commit(
            env,
            &fx.wt.path,
            &fx.wt.git_dir,
            &fx.wt.base_sha,
            &paths(&["b.txt"]),
            &title,
        )
    };
    let msg = refusal_text(run(&fx.env.clone().without("HOME")));
    assert!(msg.contains("HOME"), "{msg}");
    let empty = tempfile::tempdir().unwrap();
    let no_git = fx.env.clone().with_os("PATH", empty.path());
    assert!(matches!(run(&no_git), Err(CommitRefusal::Git(_))));
    assert_eq!(staged(&fx), "");
}

#[test]
fn a_head_that_is_not_the_expected_one_is_refused() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    let title = commit_title("# Add b").unwrap();
    for wrong in ["0".repeat(40), "main".to_string(), String::new()] {
        let got = commit(
            &fx.env,
            &fx.wt.path,
            &fx.wt.git_dir,
            &wrong,
            &paths(&["b.txt"]),
            &title,
        );
        assert!(
            matches!(got, Err(CommitRefusal::Git(_))),
            "{wrong}: {got:?}"
        );
    }
    assert_eq!(staged(&fx), "");
}

/// `commit` of `b.txt` in `folder` on `git_dir`, based on the fixture's base.
fn commit_in(fx: &Fixture, folder: &Path, git_dir: &Path) -> Result<Committed, CommitRefusal> {
    let title = commit_title("# Add b").unwrap();
    commit(
        &fx.env,
        folder,
        git_dir,
        &fx.wt.base_sha,
        &paths(&["b.txt"]),
        &title,
    )
}

#[test]
fn a_branch_that_is_not_a_helper_branch_is_refused() {
    let fx = fixture();
    // A real worktree entry, on a branch that is not a helper's.
    let other = tempfile::tempdir().unwrap();
    let folder = other.path().join("feature");
    git(
        fx.repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            folder.to_str().unwrap(),
        ],
    );
    std::fs::write(folder.join("b.txt"), "two\n").unwrap();
    let admin = fx.repo.path().join(".git/worktrees/feature");
    let msg = refusal_text(commit_in(&fx, &folder, &admin));
    assert!(msg.contains("helper branch"), "{msg}");
    assert_eq!(git(&folder, &["diff", "--cached", "--name-only"]), "");
}

#[test]
fn a_git_directory_that_is_no_worktree_entry_is_refused() {
    let fx = fixture();
    // The main repo's own `.git`: the user's branch, not a helper's.
    write(&fx, "b.txt", "two\n");
    let main_git = fx.repo.path().join(".git");
    let msg = refusal_text(commit_in(&fx, &fx.wt.path, &main_git));
    assert!(msg.contains("worktrees"), "{msg}");
    // And with the main folder, whose `.git` lies inside it.
    std::fs::write(fx.repo.path().join("b.txt"), "two\n").unwrap();
    let msg = refusal_text(commit_in(&fx, fx.repo.path(), &main_git));
    assert!(msg.contains("inside the job folder"), "{msg}");
    assert_eq!(
        git(fx.repo.path(), &["rev-parse", "HEAD"]).trim(),
        fx.wt.base_sha
    );
    assert_eq!(
        git(fx.repo.path(), &["diff", "--cached", "--name-only"]),
        ""
    );
}

#[test]
fn a_git_directory_inside_the_folder_is_refused() {
    let fx = fixture();
    write(&fx, "b.txt", "two\n");
    // A directory the worker wrote, named like a worktree entry.
    let crafted = fx.wt.path.join("evil/worktrees/x");
    std::fs::create_dir_all(&crafted).unwrap();
    let msg = refusal_text(commit_in(&fx, &fx.wt.path, &crafted));
    assert!(msg.contains("inside the job folder"), "{msg}");
    assert_eq!(staged(&fx), "");
}

#[test]
fn a_submodule_entry_of_the_base_is_never_touched_by_git_add() {
    let fx = fixture_with_submodule();
    let marker = fx.home.path().join("marker");
    // What a worker can leave in the folder of a submodule that the base commit holds: a repo at
    // the recorded commit, with a filter in its config that names a program, and a changed file
    // for the filter to run on.
    let sub = fx.wt.path.join("sub");
    git(
        fx.repo.path(),
        &[
            "clone",
            "-q",
            fx.repo.path().join("sub").to_str().unwrap(),
            sub.to_str().unwrap(),
        ],
    );
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(sub.join(".git/config"))
        .unwrap();
    std::io::Write::write_all(
        &mut config,
        format!(
            "[filter \"x\"]\n\tclean = touch '{}' && cat\n",
            marker.display()
        )
        .as_bytes(),
    )
    .unwrap();
    std::fs::write(sub.join(".git/info/attributes"), "* filter=x\n").unwrap();
    // The same size and another time: git must read the content to see that it changed, and
    // reading it runs the filter.
    std::fs::write(sub.join("f.txt"), "two\n").unwrap();

    let got = go(&fx, &["sub"], "Add sub");
    assert!(
        !marker.exists(),
        "git add ran the filter of the nested repo"
    );
    let msg = refusal_text(got);
    assert!(msg.contains("submodule"), "{msg}");
    assert_eq!(staged(&fx), "");
    // A directory over it is refused the same way.
    write(&fx, "b.txt", "two\n");
    let got = go(&fx, &["."], "Add all");
    assert!(
        !marker.exists(),
        "git add ran the filter of the nested repo"
    );
    let msg = refusal_text(got);
    assert!(msg.contains("submodule"), "{msg}");
}

#[test]
fn an_identity_variable_is_scanned_like_the_configured_email() {
    let mut fx = fixture();
    let email = ["owner", "@", "acme-corp.io"].concat();
    fx.env = fx.env.clone().with("GIT_AUTHOR_EMAIL", &email);
    write(&fx, "b.txt", &format!("contact = {email}\n"));
    match go(&fx, &["b.txt"], "Add b") {
        Err(CommitRefusal::Privacy(msg)) => assert!(msg.contains("user email"), "{msg}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(staged(&fx), "");
}

#[test]
fn no_identity_is_guessed() {
    let fx = fixture_with(false);
    write(&fx, "b.txt", "two\n");
    assert!(matches!(
        go(&fx, &["b.txt"], "Add b"),
        Err(CommitRefusal::Git(_))
    ));
    assert_eq!(
        git(&fx.wt.path, &["rev-parse", "HEAD"]).trim(),
        fx.wt.base_sha
    );
    assert_eq!(staged(&fx), "");
}

#[test]
fn git_gets_a_minimal_environment() {
    let mut fx = fixture();
    // Config injected through the environment would name another person.
    fx.env = fx
        .env
        .clone()
        .with("GIT_CONFIG_COUNT", "1")
        .with("GIT_CONFIG_KEY_0", "user.name")
        .with("GIT_CONFIG_VALUE_0", "Injected");
    write(&fx, "b.txt", "two\n");
    let sha = go(&fx, &["b.txt"], "Add b").unwrap().sha.unwrap();
    assert_eq!(
        git(fx.repo.path(), &["log", "-1", "--format=%an", &sha]),
        "Dev\n"
    );
}
