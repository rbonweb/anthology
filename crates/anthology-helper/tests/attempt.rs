//! `attempt::drive`: one worker run, read to its end, over scripted streams. The fixtures are real
//! Claude Code 2.1.332 captures (`tests/data/stream/`): `ok`, `quota-429`, `hang-before-first`
//! and the like came from a fake endpoint, `live-*` from the real Console route.

#[path = "support/fake_engine.rs"]
mod fake_engine;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anthology_helper::attempt::{AttemptEnd, Expect, Windows, drive};
use anthology_helper::engine::{Engine, EngineJob, Filter};
use anthology_helper::failover::Failure;
use anthology_helper::pairing::Endpoint;

use fake_engine::{FakeEngine, fixture_lines, fixture_with_stderr};

const MODEL: &str = "spike-provider/claude-haiku-5-5";

fn expect_model(model: &str) -> Expect {
    Expect {
        api_key_source: "apiKeyHelper".to_string(),
        model: model.to_string(),
    }
}

fn expect() -> Expect {
    expect_model(MODEL)
}

fn windows(start_ms: u64, stall_ms: u64) -> Windows {
    Windows {
        start: Duration::from_millis(start_ms),
        stall: Duration::from_millis(stall_ms),
    }
}

/// The index of the line of a fixture that holds `needle`.
fn index_of(lines: &[String], needle: &str) -> usize {
    lines
        .iter()
        .position(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle}"))
}

/// The `ok` fixture up to and with its first model message.
fn ok_until_work() -> Vec<String> {
    let lines = fixture_lines("ok");
    let n = index_of(&lines, r#""type":"assistant""#);
    lines[..=n].to_vec()
}

fn run_fixture(name: &str) -> (AttemptEnd, fake_engine::FakeRun) {
    let mut run = FakeEngine::from_fixture(name).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    (end, run)
}

#[test]
fn a_clean_stream_completes_with_tokens_and_cost() {
    let (end, run) = run_fixture("ok");
    match end {
        AttemptEnd::Completed {
            text,
            cost_usd,
            tokens,
        } => {
            assert_eq!(text, "ok");
            assert_eq!(cost_usd, Some(3.5000000000000004e-06));
            assert_eq!(tokens.input, 10);
            assert_eq!(tokens.output, 1);
            assert_eq!(tokens.cache_read + tokens.cache_write, 0);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run.stops(), 0);
}

#[test]
fn a_message_id_is_counted_once() {
    // Claude Code writes one line per content block of a message, each with the message's usage.
    let mut lines = fixture_lines("live-ok");
    let n = index_of(&lines, r#""type":"assistant""#);
    lines.insert(n, lines[n].clone());
    let mut run = FakeEngine::from_lines(&lines).run();
    let want = expect_model("console-anthropic/claude-haiku-5-5");
    match drive(&mut run, &want, &windows(1000, 1000)) {
        AttemptEnd::Completed { tokens, .. } => {
            assert_eq!(tokens.input, 2);
            assert_eq!(tokens.cache_write, 3902);
            assert_eq!(tokens.cache_read, 16836);
            assert_eq!(tokens.output, 4);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_saved_plan_login_aborts_before_any_request() {
    let mut lines = fixture_lines("ok");
    let n = index_of(&lines, r#""subtype":"init""#);
    lines[n] = lines[n].replace(
        r#""apiKeySource":"apiKeyHelper""#,
        r#""apiKeySource":"none""#,
    );
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "apiKeySource none"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_mismatched_model_aborts() {
    // The init model is the requested id unchanged; a bare id is not the prefixed one.
    let mut run = FakeEngine::from_fixture("live-unprefixed-403").run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "model claude-haiku-5-5"),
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
        let (end, run) = run_fixture(name);
        match end {
            AttemptEnd::Failed(f) => {
                assert_eq!(f, want, "{name}");
                assert!(f.kills_connection(), "{name}");
            }
            other => panic!("{name}: {other:?}"),
        }
        assert_eq!(run.stops(), 1, "{name}");
    }
}

#[test]
fn the_first_retry_decides_and_stops_the_worker() {
    // 401 and 403 are retried for minutes; the run is cut at the first `api_retry`, with the
    // rest of the stream unread.
    for (name, want) in [
        ("auth-401", Failure::Auth),
        ("access-403", Failure::Access),
        ("quota-429", Failure::Quota { resets_at: None }),
    ] {
        let lines = fixture_lines(name);
        let first_retry = index_of(&lines, r#""subtype":"api_retry""#);
        let (end, run) = run_fixture(name);
        assert!(
            matches!(&end, AttemptEnd::Failed(f) if *f == want),
            "{name}: {end:?}"
        );
        assert_eq!(run.stops(), 1, "{name}");
        // Everything after the first retry (and the exit step) is still queued.
        let total = fixture_with_stderr(name).len() + 1;
        let read = first_retry + 1 + fake_engine::stderr_lines(name).len();
        assert_eq!(run.remaining(), total - read, "{name}");
    }
}

#[test]
fn an_unprefixed_model_on_the_console_is_a_403_at_the_first_retry() {
    let mut run = FakeEngine::from_fixture("live-unprefixed-403").run();
    let want = expect_model("claude-haiku-5-5");
    let end = drive(&mut run, &want, &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Access)),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn quota_carries_resets_at() {
    // The first retry says only `rate_limit`; the reset time comes with the final error, which
    // is where a stream without retry events (or one that was not cut) ends.
    let lines: Vec<String> = fixture_lines("quota-429")
        .into_iter()
        .filter(|l| !l.contains(r#""subtype":"api_retry""#))
        .collect();
    let mut run = FakeEngine::from_lines(&lines).run();
    match drive(&mut run, &expect(), &windows(1000, 1000)) {
        AttemptEnd::Failed(f @ Failure::Quota { .. }) => {
            assert_eq!(
                f,
                Failure::Quota {
                    resets_at: Some("2026-12-05T18:00:00Z".to_string())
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
    let script = FakeEngine::from_lines(&ok_until_work())
        .without_end()
        .hang();
    let mut run = script.run();
    let t = Instant::now();
    let end = drive(&mut run, &expect(), &windows(30_000, 150));
    assert!(matches!(end, AttemptEnd::Stalled), "{end:?}");
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_worker_that_keeps_talking_is_never_cut() {
    // Whatever arrives counts as activity: a thinking event, a stderr line, a retry notice that
    // is not a failure. Ten stall windows of it, every 50 ms, with a 200 ms stall window.
    let stall = 200;
    let every = Duration::from_millis(50);
    let chatter = [
        r#"{"type":"system","subtype":"thinking_tokens","tokens":40}"#,
        "[claude-code:unrecognized_model] {\"model\":\"x\"}",
        r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":500,"error_status":500,"error":"server_error"}"#,
    ];
    let mut script = FakeEngine::default();
    for l in ok_until_work() {
        script = script.line(Duration::ZERO, &l);
    }
    for i in 0..(10 * stall / 50) {
        script = script.line(every, chatter[i % chatter.len()]);
    }
    let lines = fixture_lines("ok");
    let result = lines.last().unwrap();
    let mut run = script.line(Duration::ZERO, result).end(0).run();
    let end = drive(&mut run, &expect(), &windows(1000, stall as u64));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
    assert_eq!(run.stops(), 0);
}

#[test]
fn unrecognized_model_does_not_stop_the_run() {
    // The notice is one stderr line, before the first message.
    let lines = fixture_with_stderr("unrecognized-model");
    assert!(lines.iter().any(|l| l.contains("unrecognized_model")));
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(
        &mut run,
        &expect_model("glm-5.3-flash"),
        &windows(1000, 1000),
    );
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
    assert_eq!(run.stops(), 0);
}

#[test]
fn the_forced_default_notice_is_not_an_error() {
    let lines = fixture_with_stderr("permmode");
    assert!(
        lines
            .iter()
            .any(|l| l.contains("Permission mode forced to default"))
    );
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn a_bad_request_ends_with_its_error_message() {
    // A 400 is not retried: the error message arrives at once (here a credit message).
    let (end, _) = run_fixture("credit-low");
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Credit)),
        "{end:?}"
    );
}

#[test]
fn a_final_error_result_is_the_fallback() {
    // A stream that has only the closing `result` (no retry events, no error message) is still
    // classified, by the words of its text.
    let mut lines = ok_until_work();
    lines.push(
        r#"{"type":"result","is_error":true,"api_error_status":403,"result":"Failed to authenticate. API Error: 403 Model access is disabled"}"#.to_string(),
    );
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Access)),
        "{end:?}"
    );
}

#[test]
fn a_worker_that_exits_before_a_result_crashed() {
    let script = FakeEngine::from_lines(&ok_until_work())
        .without_end()
        .end(3);
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(end, AttemptEnd::Crashed { code: 3, .. }),
        "{end:?}"
    );
}

#[test]
fn an_error_result_of_no_known_class_is_a_crash() {
    let mut lines = ok_until_work();
    lines.push(r#"{"type":"result","is_error":true,"result":"boom"}"#.to_string());
    let mut run = FakeEngine::from_lines(&lines).run();
    let end = drive(&mut run, &expect(), &windows(1000, 1000));
    assert!(
        matches!(&end, AttemptEnd::Crashed { text, .. } if text == "boom"),
        "{end:?}"
    );
}

#[test]
fn a_go_run_ignores_the_cost_of_the_result() {
    // The Go route reports a cost with `costBasis: unknown`; the caller of a Go run drops it.
    let mut run = FakeEngine::from_fixture("unrecognized-model").run();
    let end = drive(
        &mut run,
        &expect_model("glm-5.3-flash"),
        &windows(1000, 1000),
    );
    assert!(
        matches!(&end, AttemptEnd::Completed { cost_usd: Some(c), .. } if *c > 0.0),
        "{end:?}"
    );
    match end.ignoring_cost() {
        AttemptEnd::Completed { cost_usd, .. } => assert_eq!(cost_usd, None),
        other => panic!("{other:?}"),
    }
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
