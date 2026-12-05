//! The pairing rule: no Claude model through Go, and only Claude models on Console. The provider
//! ids below are test data; they never appear in `src/`.

use anthology_helper::pairing::{
    CONSOLE_URL, Endpoint::*, GO_URL, PairError, check_pair, is_claude, model_name,
};

#[test]
fn go_refuses_every_claude_spelling() {
    for m in [
        "claude-haiku-5-5",
        "claude-sonnet-5-5",
        "console-anthropic/claude-sonnet-5-5",
        "console-anthropic-icloud/claude-haiku-5-5",
        "Claude-Haiku-5-5",
    ] {
        assert!(
            matches!(check_pair(Go, m), Err(PairError::ClaudeOnGo { .. })),
            "{m}"
        );
    }
}

#[test]
fn console_refuses_a_non_claude_model() {
    assert!(matches!(
        check_pair(Console, "glm-5.3-flash"),
        Err(PairError::NotClaudeOnConsole { .. })
    ));
}

#[test]
fn the_valid_pairs_pass() {
    assert!(check_pair(Console, "claude-haiku-5-5").is_ok());
    assert!(check_pair(Console, "p/claude-sonnet-5-5").is_ok());
    assert!(check_pair(Go, "glm-5.3-flash").is_ok());
    assert!(!is_claude("claudex-1") && is_claude("a/b/CLAUDE-x"));
}

#[test]
fn the_model_name_is_the_part_after_the_last_slash() {
    assert_eq!(model_name("a/b/claude-x"), "claude-x");
    assert_eq!(model_name("glm-5.3-flash"), "glm-5.3-flash");
    assert_eq!(model_name("trailing/"), "");
}

#[test]
fn the_error_messages_are_the_contract() {
    let go = check_pair(Go, "claude-haiku-5-5").unwrap_err().to_string();
    assert_eq!(
        go,
        "the go endpoint never runs a Claude model (claude-haiku-5-5); Claude models run only on console"
    );
    let console = check_pair(Console, "glm-5.3-flash")
        .unwrap_err()
        .to_string();
    assert_eq!(
        console,
        "the console endpoint runs Claude models only (glm-5.3-flash)"
    );
}

#[test]
fn endpoints_have_urls_names_and_parse_back() {
    assert_eq!(Console.base_url(), CONSOLE_URL);
    assert_eq!(Go.base_url(), GO_URL);
    assert_eq!(CONSOLE_URL, "https://opencode.ai/inference/anthropic");
    assert_eq!(GO_URL, "https://opencode.ai/inference/go/anthropic");
    for e in [Console, Go] {
        assert_eq!(
            anthology_helper::pairing::Endpoint::parse(e.name()),
            Some(e)
        );
    }
    assert_eq!(Console.name(), "console");
    assert_eq!(Go.name(), "go");
    assert_eq!(anthology_helper::pairing::Endpoint::parse("Console"), None);
    assert_eq!(anthology_helper::pairing::Endpoint::parse(""), None);
}
