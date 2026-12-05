//! `attempt::drive`: one worker run, read to its end, over scripted streams.

#[path = "support/fake_engine.rs"]
mod fake_engine;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anthology_helper::attempt::{AttemptEnd, Expect, Windows, drive};
use anthology_helper::engine::{Engine, EngineJob, Filter};
use anthology_helper::failover::Failure;
use anthology_helper::pairing::Endpoint;

use fake_engine::{FakeEngine, fixture_lines};

const MODEL: &str = "spike-provider/claude-haiku-5-5";

fn expect() -> Expect {
    Expect {
        api_key_source: "apiKeyHelper".to_string(),
        model: MODEL.to_string(),
    }
}

fn windows(start_ms: u64, stall_ms: u64) -> Windows {
    Windows {
        start: Duration::from_millis(start_ms),
        stall: Duration::from_millis(stall_ms),
    }
}

/// The first `n` lines of the `ok` fixture: init, the first assistant message (twice), a tool
/// result and the second assistant message.
fn ok_prefix(n: usize) -> Vec<String> {
    fixture_lines("ok").into_iter().take(n).collect()
}

#[test]
fn a_clean_stream_completes_with_tokens_and_cost() {
    let mut run = FakeEngine::from_fixture("ok").run();
    match drive(&mut run, &expect(), &windows(1000, 1000)) {
        AttemptEnd::Completed {
            text,
            cost_usd,
            tokens,
        } => {
            assert_eq!(text, "Done.");
            assert_eq!(cost_usd, Some(0.01003556));
            // msg_ok_1 appears on two lines and counts once.
            assert_eq!(tokens.input, 4);
            assert_eq!(tokens.cache_write, 21301 + 1493);
            assert_eq!(tokens.cache_read, 21301);
            assert_eq!(tokens.output, 40 + 120);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run.stops(), 0);
}

#[test]
fn a_saved_plan_login_aborts_before_any_request() {
    let mut lines = fixture_lines("ok");
    lines[0] = lines[0].replace("apiKeyHelper", "claude.ai");
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "apiKeySource claude.ai"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_mismatched_model_aborts() {
    let mut lines = fixture_lines("ok");
    lines[0] = lines[0].replace(MODEL, "other-provider/claude-sonnet-5-5");
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "model other-provider/claude-sonnet-5-5"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn an_init_without_the_fields_aborts() {
    let mut run = FakeEngine::from_lines(&[r#"{"type":"system","subtype":"init"}"#]).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(matches!(end, AttemptEnd::InitMismatch(_)), "{end:?}");
    assert_eq!(run.stops(), 1);
}

#[test]
fn credit_401_and_403_kill_the_connection() {
    for (name, want) in [
        ("credit-low", Failure::Credit),
        ("auth-401", Failure::Auth),
        ("access-403", Failure::Access),
    ] {
        let mut run = FakeEngine::from_fixture(name).run();
        match drive(&mut run, &expect(), &windows(1000, 1000)) {
            AttemptEnd::Failed(f) => {
                assert_eq!(f, want, "{name}");
                assert!(f.kills_connection(), "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
    }
}

#[test]
fn quota_carries_resets_at() {
    let mut run = FakeEngine::from_fixture("quota-429").run();
    match drive(&mut run, &expect(), &windows(1000, 1000)) {
        AttemptEnd::Failed(f @ Failure::Quota { .. }) => {
            assert_eq!(
                f,
                Failure::Quota {
                    resets_at: Some("2026-12-06T03:00:00Z".to_string())
                }
            );
            assert!(!f.kills_connection());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn silence_before_work_is_down() {
    // A long stall window: only the start window may cut this run.
    let script = FakeEngine::from_fixture("hang-before-first")
        .without_end()
        .hang();
    let mut run = script.run();
    let t = Instant::now();
    let end = drive(&mut run, &expect(), &windows(150, 30_000));
    assert!(matches!(end, AttemptEnd::Failed(Failure::Down)), "{end:?}");
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(run.stops(), 1);
}

#[test]
fn silence_after_work_is_a_stall() {
    // A long start window: only the stall window may cut this run.
    let script = FakeEngine::from_lines(&ok_prefix(5)).without_end().hang();
    let mut run = script.run();
    let t = Instant::now();
    let end = drive(&mut run, &expect(), &windows(30_000, 150));
    assert!(matches!(end, AttemptEnd::Stalled), "{end:?}");
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_worker_that_keeps_talking_is_never_cut() {
    let stall = 200;
    let every = Duration::from_millis(50);
    let mut script = FakeEngine::default();
    let lines = fixture_lines("ok");
    // init and the first assistant message, then ten stall windows of chatter, then the rest.
    script = script
        .line(Duration::ZERO, &lines[0])
        .line(Duration::ZERO, &lines[1]);
    for _ in 0..(10 * stall / 50) {
        script = script.line(every, &lines[3]);
    }
    for l in &lines[4..] {
        script = script.line(Duration::ZERO, l);
    }
    let mut run = script.end(0).run();
    let end = drive(&mut run, &expect(), &windows(1000, stall));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
    assert_eq!(run.stops(), 0);
}

#[test]
fn unrecognized_model_does_not_stop_the_run() {
    let mut run = FakeEngine::from_fixture("unrecognized-model").run();
    let want = Expect {
        api_key_source: "apiKeyHelper".to_string(),
        model: "glm-5.3-flash".to_string(),
    };
    match drive(&mut run, &want, &windows(1000, 1000)) {
        AttemptEnd::Completed { text, tokens, .. } => {
            assert_eq!(text, "Finished.");
            assert_eq!(tokens.input, 10);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_forced_default_notice_is_not_an_error() {
    let notice = "\u{26a0} Permission mode forced to default \u{2014} CLAUDE_CODE_SUBPROCESS_ENV_SCRUB is set (allowed_non_write_users hardening). Declare allowedTools explicitly, or set CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=0 to opt out.";
    let mut lines = vec![notice.to_string()];
    lines.extend(fixture_lines("ok"));
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn an_api_error_after_work_fails() {
    let mut lines = ok_prefix(3);
    lines.push(fixture_lines("access-403")[1].clone());
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Access)),
        "{end:?}"
    );
}

#[test]
fn a_worker_that_exits_before_a_result_crashed() {
    let script = FakeEngine::from_lines(&ok_prefix(3)).without_end().end(3);
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Crashed { code: 3, .. }),
        "{end:?}"
    );
}

#[test]
fn an_error_result_of_no_known_class_is_a_crash() {
    let mut lines = ok_prefix(3);
    lines.push(r#"{"type":"result","is_error":true,"result":"boom"}"#.to_string());
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::Crashed { text, .. } if text == "boom"),
        "{end:?}"
    );
}

#[test]
fn an_error_result_of_a_known_class_fails() {
    let mut lines = ok_prefix(3);
    lines.push(
        r#"{"type":"result","is_error":true,"result":"Credit balance is too low"}"#.to_string(),
    );
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Credit)),
        "{end:?}"
    );
}

#[test]
fn an_engine_starts_a_run_through_the_trait() {
    let engine = FakeEngine::from_fixture("ok");
    let job = EngineJob {
        folder: PathBuf::from("/home/tester/job"),
        run_dir: PathBuf::from("/home/tester/run"),
        endpoint: Endpoint::Console,
        model_id: MODEL.to_string(),
        brief: "do it".to_string(),
        filter: Filter {
            allowed_tools: vec![],
            disallowed_tools: vec![],
            allow_rules: vec![],
            deny_rules: vec![],
        },
        mcp_config: None,
        key_helper: PathBuf::from("/home/tester/run/key.sh"),
        log: PathBuf::from("/home/tester/run/log.jsonl"),
    };
    let mut run = engine.start(&job).expect("start");
    let end = drive(run.as_mut(), &expect(), &windows(1000, 1000));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}
