//! The attribution rule exists twice: `plugins/anthology/hooks/no-attribution.sh` (a shell hook on
//! every Bash call) and `anthology_memory::commit_scan::attribution_found` (the check the helper
//! runs on a commit message before it commits). They must agree. This test runs the real script
//! on a corpus of commit messages and compares its verdict with the Rust rule, so a change to one
//! side that the other does not follow fails here.
//!
//! The assistant's name and its maker's name are built from parts, so this file holds neither
//! word and trips no scanner.

use std::io::Write;
use std::process::{Command, Stdio};

use anthology_memory::commit_scan::attribution_found;
use anthology_pycompat::json::{self, Value};
use repo_tests::repo;

const SCRIPT: &str = "plugins/anthology/hooks/no-attribution.sh";

const ASSISTANT: &str = concat!("Cla", "ude");
const MAKER: &str = concat!("Anthro", "pic");

/// A Bash PreToolUse input for `git commit -m '<msg>'`, spelled as Claude Code sends it.
fn hook_input(msg: &str) -> String {
    let command = format!("git commit -m '{msg}'");
    let mut tool_input = json::Map::new();
    tool_input.insert("command".into(), Value::Str(command));
    let mut m = json::Map::new();
    m.insert("tool_name".into(), Value::Str("Bash".into()));
    m.insert("tool_input".into(), Value::Object(tool_input));
    json::dumps(&Value::Object(m), &json::PY_DEFAULT)
}

/// True when the hook script denies a commit with this message.
fn script_denies(msg: &str) -> bool {
    let mut child = Command::new("/bin/sh")
        .arg(repo::path(SCRIPT))
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(hook_input(msg).as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0), "script exit for {msg:?}");
    String::from_utf8_lossy(&out.stdout).contains("\"permissionDecision\":\"deny\"")
}

#[test]
fn the_rust_rule_and_the_hook_script_agree_on_every_message() {
    // (message, whether both must deny)
    let corpus: Vec<(String, bool)> = vec![
        ("fix: tidy the parser".into(), false),
        (
            format!("feat: add x\n\nCo-Authored-By: {ASSISTANT} <noreply@example.test>"),
            true,
        ),
        // the name sits on the line after the trailer: no match
        (
            format!("feat: add x\n\nCo-Authored-By:\n{ASSISTANT} <noreply@example.test>"),
            false,
        ),
        (
            format!("CO-AUTHORED-BY: {}", ASSISTANT.to_uppercase()),
            true,
        ),
        (
            format!("docs: x\n\nGenerated with [{ASSISTANT} Code]"),
            true,
        ),
        (format!("generated with {}", ASSISTANT.to_lowercase()), true),
        ("docs: x\n\nGenerated with tools".into(), false),
        (
            "feat: x\n\nCo-Authored-By: Ada Lovelace <ada@example.test>".into(),
            false,
        ),
        (
            format!("feat: x\n\nCo-Authored-By: {MAKER} <noreply@example.test>"),
            true,
        ),
        (format!("docs: x\n\nGenerated with   {ASSISTANT}"), true),
        // "Generated with" and the name on two lines: no match
        (format!("docs: x\n\nGenerated with\n{ASSISTANT}"), false),
        (
            format!("feat: x\n\nCo-Authored-By: A. Person (pairing with {ASSISTANT} later)"),
            true,
        ),
        // The hook sees a tab as the two characters `\t`, which are no space: no match.
        (format!("docs: x\n\nGenerated with\t{ASSISTANT}"), false),
        // A carriage return ends the line for the hook too: no match.
        (format!("docs: x\n\nGenerated with\r{ASSISTANT}"), false),
        (
            format!("feat: x\n\nCo-Authored-By: A. Person\r{ASSISTANT}"),
            false,
        ),
        // In a trailer the name may follow any text, a tab included.
        (format!("feat: x\n\nCo-Authored-By:\t{ASSISTANT}"), true),
    ];
    assert_eq!(corpus.len(), 16);
    for (msg, expect) in &corpus {
        assert_eq!(attribution_found(msg), *expect, "the Rust rule on {msg:?}");
        assert_eq!(script_denies(msg), *expect, "the hook script on {msg:?}");
    }
}
