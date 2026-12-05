//! Scope and diff checks (helper engine, Task 11): what a helper job may touch, and what it did.

use std::path::Path;

use anthology_core::Env;
use anthology_core::git::{Git, RealGit};
use anthology_helper::scope::{
    Change, Violation, changes, check, is_protected, is_test_path, parse_scope, text_size,
};

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn scope_of(items: &[&str]) -> anthology_helper::scope::Scope {
    parse_scope(&strings(items)).expect("scope")
}

fn tracked(path: &str) -> Change {
    Change {
        path: path.to_string(),
        untracked: false,
        link: false,
    }
}

fn untracked(path: &str) -> Change {
    Change {
        path: path.to_string(),
        untracked: true,
        link: false,
    }
}

fn link(path: &str) -> Change {
    Change {
        path: path.to_string(),
        untracked: true,
        link: true,
    }
}

#[test]
fn a_link_in_a_change_is_refused_whatever_the_scope() {
    let scope = scope_of(&["src/", "docs/a.md"]);
    assert_eq!(
        check(&[link("src/ci"), link("docs/a.md")], &scope, true),
        vec![
            Violation::Link("src/ci".to_string()),
            Violation::Link("docs/a.md".to_string()),
        ]
    );
    // A tracked path that became a link (a type change) counts too.
    let retyped = Change {
        path: "src/a.rs".to_string(),
        untracked: false,
        link: true,
    };
    assert_eq!(
        check(&[retyped], &scope, true),
        vec![Violation::Link("src/a.rs".to_string())]
    );
}

#[test]
fn a_nested_repo_is_refused_whatever_the_scope() {
    let scope = scope_of(&["src/"]);
    assert_eq!(
        check(&[untracked("src/nested/")], &scope, true),
        vec![Violation::Nested("src/nested/".to_string())]
    );
}

#[test]
fn scope_refuses_escapes() {
    for bad in [
        "../a", "a/../b", "/a", ".git", ".git/x", "a/.git/x", ".GIT/x", "", "./", "/", "a\0b",
    ] {
        assert!(parse_scope(&strings(&[bad])).is_err(), "{bad:?}");
    }
    assert!(parse_scope(&[]).is_err());
    // One bad entry refuses the whole scope.
    assert!(parse_scope(&strings(&["src/", "../a"])).is_err());
}

#[test]
fn scope_entries_are_normalized() {
    let scope = scope_of(&["./src/", "docs/a.md", ".//lib//"]);
    assert_eq!(scope.entries(), ["src", "docs/a.md", "lib"]);
    assert!(scope.contains("src"));
    assert!(scope.contains("src/a/b.rs"));
    assert!(!scope.contains("srcx/a.rs"));
    assert!(!scope.contains("sr"));
    assert!(scope.contains("docs/a.md"));
    assert!(!scope.contains("docs"));
    assert!(scope.names_exactly("docs/a.md"));
    assert!(scope.names_exactly("src"));
    assert!(!scope.names_exactly("src/a.rs"));
}

#[test]
fn a_tracked_change_outside_is_outside_and_an_untracked_one_is_stray() {
    let scope = scope_of(&["src/"]);
    let found = check(
        &[
            tracked("lib/x.rs"),
            untracked("notes.txt"),
            tracked("src/a.rs"),
        ],
        &scope,
        false,
    );
    assert_eq!(
        found,
        vec![
            Violation::Outside("lib/x.rs".to_string()),
            Violation::Stray("notes.txt".to_string()),
        ]
    );
}

#[test]
fn a_new_file_inside_the_scope_is_fine() {
    let scope = scope_of(&["src/", "docs/a.md"]);
    let found = check(
        &[
            untracked("src/new.rs"),
            untracked("src/deep/er/new.rs"),
            untracked("docs/a.md"),
        ],
        &scope,
        false,
    );
    assert_eq!(found, vec![]);
}

#[test]
fn a_protected_path_needs_an_exact_scope_entry() {
    let folder = scope_of(&["src/"]);
    assert_eq!(
        check(&[tracked("src/.env")], &folder, false),
        vec![Violation::Protected("src/.env".to_string())]
    );
    let exact = scope_of(&["package.json"]);
    assert_eq!(check(&[tracked("package.json")], &exact, false), vec![]);
    // A folder entry never covers a protected folder's files, and a protected file in an
    // unnamed folder stays refused.
    let github = scope_of(&["src/", ".github/"]);
    assert_eq!(
        check(&[tracked(".github/workflows/ci.yml")], &github, false),
        vec![Violation::Protected(".github/workflows/ci.yml".to_string())]
    );
    let named = scope_of(&[".github/workflows/ci.yml"]);
    assert_eq!(
        check(&[tracked(".github/workflows/ci.yml")], &named, false),
        vec![]
    );
    // A protected path that is not in the scope at all is protected, not merely outside.
    assert_eq!(
        check(&[tracked("package.json")], &folder, false),
        vec![Violation::Protected("package.json".to_string())]
    );
}

#[test]
fn the_git_folder_never_passes() {
    let scope = scope_of(&["src/"]);
    assert_eq!(
        check(&[tracked(".git/hooks/pre-commit")], &scope, true),
        vec![Violation::Protected(".git/hooks/pre-commit".to_string())]
    );
    assert!(is_protected(".git/config"));
    assert!(is_protected("sub/.git"));
}

#[test]
fn the_protected_list_matches_the_brief() {
    for path in [
        ".git/config",
        ".claude/settings.json",
        ".github/workflows/ci.yml",
        ".opencode/x.json",
        ".gitlab-ci.yml",
        ".circleci/config.yml",
        ".buildkite/pipeline.yml",
        ".husky/pre-commit",
        ".githooks/pre-push",
        ".pre-commit-config.yaml",
        ".travis.yml",
        "azure-pipelines.yml",
        "Jenkinsfile",
        ".mcp.json",
        ".vscode/tasks.json",
        ".devcontainer/devcontainer.json",
        ".envrc",
        ".gitmodules",
        ".gitattributes",
        "package.json",
        ".env",
        ".env.local",
        "a/b/.env.production",
        "pkg/package.json",
        "sub/.github/x.yml",
        ".GitHub/x.yml",
        "package.JSON",
        "sub/Package.Json",
        ".ENV",
        "a/.ENV.Local",
        ".ENVRC",
        "JENKINSFILE",
        ".Git/config",
        "AZURE-PIPELINES.YML",
    ] {
        assert!(is_protected(path), "{path}");
    }
    for path in [
        "src/main.rs",
        "README.md",
        "environment.rs",
        "src/envelope.rs",
        ".environment",
        "foo.env",
        "package.json.bak",
        "my-Jenkinsfile",
        "docs/github.md",
        "src/vscode/a.rs",
    ] {
        assert!(!is_protected(path), "{path}");
    }
}

#[test]
fn test_edits_fail_unless_the_job_writes_tests() {
    let scope = scope_of(&["src/", "tests/"]);
    let edits = [
        tracked("tests/a.rs"),
        untracked("src/new_test.go"),
        tracked("src/conftest.py"),
    ];
    assert_eq!(
        check(&edits, &scope, false),
        vec![
            Violation::TestEdited("tests/a.rs".to_string()),
            Violation::TestEdited("src/new_test.go".to_string()),
            Violation::TestEdited("src/conftest.py".to_string()),
        ]
    );
    assert_eq!(check(&edits, &scope, true), vec![]);
    // Writing tests does not widen the scope.
    assert_eq!(
        check(&[tracked("other/tests/a.rs")], &scope, true),
        vec![Violation::Outside("other/tests/a.rs".to_string())]
    );
}

#[test]
fn the_test_path_list_matches_the_brief() {
    for path in [
        "test/a.rs",
        "src/tests/a.rs",
        "pkg/__tests__/a.js",
        "spec/a.rb",
        "src/specs/a.rb",
        "testdata/x.json",
        "a/Tests/b.cs",
        "src/TEST_a.py",
        "src/A_Test.go",
        "src/CONFTEST.PY",
        "src/__TESTS__/a.js",
        "test_a.py",
        "src/a_test.go",
        "src/a.test.ts",
        "src/a.spec.ts",
        "src/a_spec.rb",
        "src/conftest.py",
    ] {
        assert!(is_test_path(path), "{path}");
    }
    for path in [
        "src/main.rs",
        "src/contest.py",
        "src/attest.rs",
        "src/latest.rs",
        "src/testing.rs",
        "src/protest/a.rs",
        "src/a_testing.go",
        "src/conftest.rs",
        "src/a.tests.ts",
        "src/speculate.rs",
    ] {
        assert!(!is_test_path(path), "{path}");
    }
}

#[test]
fn violations_print_a_quoted_cut_path() {
    let shown = Violation::Outside("a\nb\x1b[31m\"c\"".to_string()).to_string();
    assert!(
        !shown.contains('\n') && !shown.contains('\x1b'),
        "{shown:?}"
    );
    assert!(shown.contains("\\n") && shown.contains("\\\""), "{shown}");
    let long = Violation::Stray("x".repeat(200)).to_string();
    assert!(long.len() < 140, "{} bytes", long.len());
    for v in [
        Violation::Link("p".to_string()),
        Violation::Nested("p".to_string()),
        Violation::Outside("p".to_string()),
        Violation::Protected("p".to_string()),
        Violation::TestEdited("p".to_string()),
        Violation::Stray("p".to_string()),
    ] {
        assert!(v.to_string().contains("\"p\""), "{v}");
    }
}

fn write(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    std::fs::write(path, bytes).expect("write");
}

#[test]
fn text_size_counts_text_and_stops_at_the_cap() {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path();
    write(root, "src/a.rs", &[b'a'; 10]);
    write(root, "src/sub/b.txt", &[b'b'; 20]);
    // A NUL in the first 8 KiB makes a file binary; one just past it does not.
    let mut binary = vec![b'x'; 8192];
    binary[8191] = 0;
    write(root, "src/last_byte_nul.dat", &binary);
    let mut text = vec![b'x'; 9000];
    text[8192] = 0;
    write(root, "src/late_nul.txt", &text);
    write(root, "src/empty.txt", b"");
    write(root, "outside/x.txt", &[b'o'; 1000]);
    std::os::unix::fs::symlink(root.join("outside/x.txt"), root.join("src/link.txt"))
        .expect("link");
    let scope = scope_of(&["src/", "missing/"]);
    assert_eq!(text_size(root, &scope, u64::MAX), Ok(10 + 20 + 9000));
    assert_eq!(text_size(root, &scope, 9030), Ok(9030));

    // Past the cap it stops: the result is over the cap and short of the full count.
    let many = tempfile::tempdir().expect("many");
    for name in ["a", "b", "c", "d"] {
        write(many.path(), &format!("d/{name}.txt"), &[b'z'; 100]);
    }
    let scope = scope_of(&["d"]);
    assert_eq!(text_size(many.path(), &scope, 400), Ok(400));
    let capped = text_size(many.path(), &scope, 150).expect("size");
    assert!(capped > 150 && capped < 400, "{capped}");
}

#[test]
fn text_size_skips_an_entry_behind_a_linked_folder() {
    let dir = tempfile::tempdir().expect("dir");
    let root = dir.path();
    write(root, "elsewhere/sub/x.txt", &[b'x'; 50]);
    write(root, "real/sub/y.txt", &[b'y'; 7]);
    std::os::unix::fs::symlink(root.join("elsewhere"), root.join("link")).expect("link");
    let behind = scope_of(&["link/sub"]);
    assert_eq!(text_size(root, &behind, u64::MAX), Ok(0));
    let mixed = scope_of(&["link/sub/x.txt", "real/sub"]);
    assert_eq!(text_size(root, &mixed, u64::MAX), Ok(7));
}

#[test]
fn text_size_counts_a_file_once_and_takes_a_file_entry() {
    let dir = tempfile::tempdir().expect("dir");
    write(dir.path(), "src/a.rs", &[b'a'; 10]);
    write(dir.path(), "src/b.rs", &[b'b'; 5]);
    let scope = scope_of(&["src", "src/a.rs", "src/b.rs"]);
    assert_eq!(text_size(dir.path(), &scope, u64::MAX), Ok(15));
    let one = scope_of(&["src/a.rs"]);
    assert_eq!(text_size(dir.path(), &one, u64::MAX), Ok(10));
}

/// The real git, if this machine has one, without any user or system config.
fn real_git_env(home: &Path) -> Option<Env> {
    let path = std::env::var_os("PATH")?;
    let env = Env::default()
        .with_os("PATH", path)
        .with_os("HOME", home)
        .with("GIT_CONFIG_NOSYSTEM", "1")
        .with("GIT_CONFIG_GLOBAL", "/dev/null")
        .with("LC_ALL", "C");
    let probe = RealGit.run(&env, home, &["--version"])?;
    (probe.code == 0).then_some(env)
}

fn git(env: &Env, cwd: &Path, args: &[&str]) {
    let out = RealGit.run(env, cwd, args).expect("git ran");
    assert_eq!(
        out.code,
        0,
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn changes_reads_porcelain_with_spaces_in_names() {
    let home = tempfile::tempdir().expect("home");
    let Some(env) = real_git_env(home.path()) else {
        eprintln!("skipped: no git on PATH");
        return;
    };
    let repo = tempfile::tempdir().expect("repo");
    let root = repo.path();
    git(&env, root, &["init", "-q"]);
    write(root, "a b.txt", b"one\n");
    write(root, "gone.txt", b"bye\n");
    write(root, "dir with space/kept.txt", b"keep\n");
    write(root, "caf\u{e9}.txt", b"menu\n");
    write(root, "renamed-from.txt", b"same content\n");
    git(&env, root, &["add", "-A"]);
    git(
        &env,
        root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    // A tracked edit, a deletion, a staged edit, an untracked file in a new folder with spaces,
    // an untracked file with a quote in its name, and a rename git must not pair up.
    write(root, "a b.txt", b"two\n");
    std::fs::remove_file(root.join("gone.txt")).expect("rm");
    write(root, "caf\u{e9}.txt", b"menu 2\n");
    git(&env, root, &["add", "caf\u{e9}.txt"]);
    write(root, "new dir/new file.txt", b"n\n");
    write(root, "q\"uote.txt", b"q\n");
    git(&env, root, &["mv", "renamed-from.txt", "renamed to.txt"]);

    let mut found = changes(&env, root, &root.join(".git")).expect("changes");
    found.sort_by(|a, b| a.path.cmp(&b.path));
    let got: Vec<(&str, bool)> = found
        .iter()
        .map(|c| (c.path.as_str(), c.untracked))
        .collect();
    assert_eq!(
        got,
        vec![
            ("a b.txt", false),
            ("caf\u{e9}.txt", false),
            ("gone.txt", false),
            ("new dir/new file.txt", true),
            ("q\"uote.txt", true),
            ("renamed to.txt", false),
            ("renamed-from.txt", false),
        ]
    );
}

#[test]
fn links_and_nested_repos_in_real_git_are_violations() {
    let home = tempfile::tempdir().expect("home");
    let Some(env) = real_git_env(home.path()) else {
        eprintln!("skipped: no git on PATH");
        return;
    };
    let repo = tempfile::tempdir().expect("repo");
    let root = repo.path();
    git(&env, root, &["init", "-q"]);
    write(root, "src/a.rs", b"fn a() {}\n");
    write(root, "src/t.txt", b"text\n");
    git(&env, root, &["add", "-A"]);
    git(
        &env,
        root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    // A link into a protected folder, a link to a system file, a tracked file that becomes a
    // link, and a nested repository.
    std::os::unix::fs::symlink("../.github", root.join("src/ci")).expect("ci link");
    std::os::unix::fs::symlink("/etc/passwd", root.join("src/pw")).expect("pw link");
    std::fs::remove_file(root.join("src/t.txt")).expect("rm");
    std::os::unix::fs::symlink("a.rs", root.join("src/t.txt")).expect("retype");
    write(root, "src/nested/file.txt", b"inner\n");
    git(&env, &root.join("src/nested"), &["init", "-q"]);
    write(root, "src/plain.rs", b"fn p() {}\n");

    // Git lists tracked changes before untracked ones.
    let mut found = changes(&env, root, &root.join(".git")).expect("changes");
    found.sort_by(|a, b| a.path.cmp(&b.path));
    let flags: Vec<(&str, bool)> = found.iter().map(|c| (c.path.as_str(), c.link)).collect();
    assert_eq!(
        flags,
        vec![
            ("src/ci", true),
            ("src/nested/", false),
            ("src/plain.rs", false),
            ("src/pw", true),
            ("src/t.txt", true),
        ]
    );
    let scope = scope_of(&["src/"]);
    assert_eq!(
        check(&found, &scope, false),
        vec![
            Violation::Link("src/ci".to_string()),
            Violation::Nested("src/nested/".to_string()),
            Violation::Link("src/pw".to_string()),
            Violation::Link("src/t.txt".to_string()),
        ]
    );
}

#[test]
fn changes_of_a_clean_repo_is_empty_and_a_non_repo_is_an_error() {
    let home = tempfile::tempdir().expect("home");
    let Some(env) = real_git_env(home.path()) else {
        eprintln!("skipped: no git on PATH");
        return;
    };
    let repo = tempfile::tempdir().expect("repo");
    git(&env, repo.path(), &["init", "-q"]);
    let dot = repo.path().join(".git");
    assert_eq!(changes(&env, repo.path(), &dot), Ok(vec![]));
    let plain = tempfile::tempdir().expect("plain");
    assert!(changes(&env, plain.path(), &plain.path().join(".git")).is_err());
    let missing = plain.path().join("missing");
    assert!(changes(&env, &missing, &missing.join(".git")).is_err());
    // A git directory that is not one is an error, whatever the folder holds.
    assert!(changes(&env, repo.path(), &plain.path().join(".git")).is_err());
}
