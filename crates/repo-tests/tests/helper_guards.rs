//! Repo guards for the helper engine: no hard-coded provider id, no console setup command, no
//! spend or turn caps, none of the Claude flags the helper must never pass, and nothing that
//! touches extra usage. Each needle is built from parts, so this file never contains the text it
//! forbids.

use std::path::{Path, PathBuf};

use repo_tests::repo;

/// The helper's own source: the engine crate, the CLI command and the runtime it calls.
const HELPER_ROOTS: [&str; 4] = [
    "crates/anthology-helper/src",
    "crates/anthology-cli/src/cmd/helper.rs",
    "crates/anthology-cli/src/cmd/helper",
    "crates/anthology-runtime/src",
];

/// Every file under `dir` (or `dir` itself when it is a file), in a stable order.
fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.is_file() {
        out.push(dir.to_path_buf());
        return;
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for entry in entries {
        if entry.is_dir() {
            files_under(&entry, out);
        } else {
            out.push(entry);
        }
    }
}

/// `crates/*/src` for every crate.
fn crate_src_roots() -> Vec<String> {
    let mut roots = Vec::new();
    for name in repo::list_dir("crates") {
        let src = format!("crates/{name}/src");
        if repo::path(&src).is_dir() {
            roots.push(src);
        }
    }
    assert!(!roots.is_empty(), "no crates/*/src found");
    roots
}

/// The `file:line` of every line under `roots` that contains one of `needles`. Files that are not
/// UTF-8 text are skipped. A root that does not exist is a failure, so a rename cannot hide a hit.
fn hits(roots: &[String], needles: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for root in roots {
        let base = repo::path(root);
        assert!(base.exists(), "scanned root is missing: {root}");
        let mut files = Vec::new();
        files_under(&base, &mut files);
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            for (i, line) in text.lines().enumerate() {
                if let Some(needle) = needles.iter().find(|n| line.contains(n.as_str())) {
                    let rel = file.strip_prefix(repo::root()).unwrap_or(&file);
                    found.push(format!("{}:{}: {needle}", rel.display(), i + 1));
                }
            }
        }
    }
    found
}

fn helper_roots() -> Vec<String> {
    HELPER_ROOTS.iter().map(|r| (*r).to_string()).collect()
}

fn needles(list: &[&[&str]]) -> Vec<String> {
    list.iter().map(|parts| parts.concat()).collect()
}

fn assert_absent(roots: &[String], needles: &[String], why: &str) {
    let found = hits(roots, needles);
    assert!(found.is_empty(), "{why}:\n{}", found.join("\n"));
}

#[test]
fn no_provider_id_is_hardcoded() {
    assert_absent(
        &helper_roots(),
        &needles(&[&["console", "-", "anthropic"]]),
        "a provider id is hard-coded",
    );
}

#[test]
fn no_console_setup_command_anywhere() {
    let mut roots = crate_src_roots();
    roots.push("plugins".to_string());
    assert_absent(
        &roots,
        &needles(&[&["@opencode", "/", "console"]]),
        "the console setup command is named",
    );
}

#[test]
fn no_caps_flags() {
    assert_absent(
        &helper_roots(),
        &needles(&[
            &["--max", "-turns"],
            &["--max", "-budget", "-usd"],
            &["max", "_turns"],
            &["max", "_budget"],
        ]),
        "a turn or spend cap is set",
    );
}

#[test]
fn no_forbidden_claude_flags() {
    assert_absent(
        &helper_roots(),
        &needles(&[
            &["--ba", "re"],
            &["--setting", "-sources"],
            &["--permission", "-mode"],
            &["dont", "Ask"],
        ]),
        "a forbidden Claude flag is passed",
    );
}

#[test]
fn nothing_touches_extra_usage() {
    assert_absent(
        &helper_roots(),
        &needles(&[
            &["extra", "_usage"],
            &["extra", "Usage"],
            &["extra", "-usage"],
        ]),
        "extra usage is touched",
    );
}
