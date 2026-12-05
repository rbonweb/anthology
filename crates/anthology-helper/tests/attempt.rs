//! `attempt::drive`: one worker run, read to its end, over scripted streams. The fixtures are real
//! Claude Code 2.1.332 captures (`tests/data/stream/`): `ok`, `quota-429`, `hang-before-first`
//! and the like came from a fake endpoint, `live-*` from the real Console route. Time is virtual
//! in the fake engine, so a gap of minutes costs nothing.

#[path = "support/fake_engine.rs"]
mod fake_engine;

use std::path::PathBuf;
use std::time::Duration;

use anthology_helper::attempt::{AttemptEnd, Expect, MIN_WINDOW, Windows, drive};
use anthology_helper::engine::{Engine, EngineJob, Filter};
use anthology_helper::failover::Failure;
use anthology_helper::pairing::Endpoint;

use fake_engine::{FakeEngine, FakeRun, fixture_lines, stderr_lines};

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

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn windows(start: u64, stall: u64) -> Windows {
    Windows {
        start: secs(start),
        stall: secs(stall),
    }
}

/// Windows far above the floor and above every gap a test scripts.
fn wide() -> Windows {
    windows(300, 300)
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

fn init_line() -> String {
    let lines = fixture_lines("ok");
    lines[index_of(&lines, r#""subtype":"init""#)].clone()
}

fn assistant(id: &str, input: u64, output: u64) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"id":"{id}","content":[],"usage":{{"input_tokens":{input},"output_tokens":{output}}}}}}}"#
    )
}

fn run_fixture(name: &str) -> (AttemptEnd, FakeRun) {
    let mut run = FakeEngine::from_fixture(name).run();
    let end = drive(&mut run, &expect(), &wide());
    (end, run)
}

fn drive_lines(lines: &[String]) -> (AttemptEnd, FakeRun) {
    let mut run = FakeEngine::from_lines(lines).run();
    let end = drive(&mut run, &expect(), &wide());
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
            // The result's own usage: its output count (5) is the whole run's, where the
            // message line (1) was taken early.
            assert_eq!(tokens.input, 10);
            assert_eq!(tokens.output, 5);
            assert_eq!(tokens.cache_read + tokens.cache_write, 0);
        }
        other => panic!("{other:?}"),
    }
    // The attempt is over, so the worker is stopped; stopping twice is allowed.
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_real_console_run_completes_with_its_result_usage() {
    let mut run = FakeEngine::from_fixture("live-ok").run();
    let want = expect_model("console-anthropic/claude-haiku-5-5");
    match drive(&mut run, &want, &wide()) {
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
fn without_a_result_usage_the_distinct_message_ids_sum() {
    // A message id counts once however many lines carry it.
    let lines = [
        init_line(),
        assistant("m1", 3, 1),
        assistant("m1", 3, 1),
        assistant("m2", 10, 20),
        r#"{"type":"result","is_error":false,"result":"x"}"#.to_string(),
    ];
    match drive_lines(&lines).0 {
        AttemptEnd::Completed { tokens, .. } => {
            assert_eq!(tokens.input, 13);
            assert_eq!(tokens.output, 21);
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
    let (end, run) = drive_lines(&lines);
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "apiKeySource none"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_mismatched_model_aborts() {
    // The init model is the requested id unchanged; a bare id is not the prefixed one.
    let (end, run) = run_fixture("live-unprefixed-403");
    assert!(
        matches!(&end, AttemptEnd::InitMismatch(m) if m == "model claude-haiku-5-5"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn an_init_without_the_fields_aborts() {
    let lines = [r#"{"type":"system","subtype":"init"}"#.to_string()];
    let (end, run) = drive_lines(&lines);
    assert!(matches!(end, AttemptEnd::InitMismatch(_)), "{end:?}");
    assert_eq!(run.stops(), 1);
}

#[test]
fn work_before_an_init_aborts() {
    let result = r#"{"type":"result","is_error":false,"result":"x"}"#.to_string();
    for lines in [
        vec![assistant("m1", 1, 1), init_line()],
        vec![result.clone(), init_line()],
    ] {
        let (end, run) = drive_lines(&lines);
        assert!(
            matches!(&end, AttemptEnd::InitMismatch(m) if m == "no init"),
            "{end:?}"
        );
        assert_eq!(run.stops(), 1);
        // The init after it was never read.
        assert_eq!(run.remaining(), 2);
    }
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
        let total = lines.len() + stderr_lines(name).len() + 1;
        let read = first_retry + 1 + stderr_lines(name).len();
        assert_eq!(run.remaining(), total - read, "{name}");
    }
}

#[test]
fn an_unprefixed_model_on_the_console_is_a_403_at_the_first_retry() {
    let mut run = FakeEngine::from_fixture("live-unprefixed-403").run();
    let want = expect_model("claude-haiku-5-5");
    let end = drive(&mut run, &want, &wide());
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
    match drive_lines(&lines).0 {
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
    let script = FakeEngine::from_fixture("hang-before-first")
        .without_end()
        .hang();
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &windows(120, 3000));
    assert!(matches!(end, AttemptEnd::Failed(Failure::Down)), "{end:?}");
    assert!(run.windows().iter().all(|w| *w == secs(120)));
    assert_eq!(run.stops(), 1);
}

#[test]
fn silence_after_work_is_a_stall() {
    let script = FakeEngine::from_lines(&ok_until_work())
        .without_end()
        .hang();
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &windows(3000, 120));
    assert!(matches!(end, AttemptEnd::Stalled), "{end:?}");
    // The start window until the first model message, the stall window after it.
    assert_eq!(run.windows().last(), Some(&secs(120)));
    assert!(
        run.windows()[..run.windows().len() - 1]
            .iter()
            .all(|w| *w == secs(3000))
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_window_never_drops_below_the_floor() {
    // 40 s of silence is normal while Claude Code retries; windows of 0 and 30 s are lifted.
    assert_eq!(MIN_WINDOW, secs(60));
    let first_message = ok_until_work().last().unwrap().clone();
    let result = fixture_lines("ok").last().unwrap().clone();
    for stall in [0, 30] {
        for start in [0, 30] {
            let script = FakeEngine::default()
                .line(secs(40), &init_line())
                .line(secs(40), &first_message)
                .line(secs(40), &result);
            let mut run = script.end(0).run();
            let end = drive(&mut run, &expect(), &windows(start, stall));
            assert!(
                matches!(end, AttemptEnd::Completed { .. }),
                "start {start} stall {stall}: {end:?}"
            );
            assert!(run.windows().iter().all(|w| *w >= MIN_WINDOW));
        }
    }
}

#[test]
fn a_gap_longer_than_the_floor_still_stalls() {
    let script = FakeEngine::from_lines(&ok_until_work())
        .without_end()
        .line(secs(61), &fixture_lines("ok").last().unwrap().clone());
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &windows(0, 0));
    assert!(matches!(end, AttemptEnd::Stalled), "{end:?}");
}

#[test]
fn a_worker_that_keeps_talking_is_never_cut() {
    // Whatever arrives counts as activity: a thinking event, a stderr line, a retry notice that
    // is not a failure. Ten stall windows of it, one line every 50 s, with a 60 s stall window.
    let chatter = [
        r#"{"type":"system","subtype":"thinking_tokens","tokens":40}"#,
        "[claude-code:unrecognized_model] {\"model\":\"x\"}",
        r#"{"type":"system","subtype":"api_retry","attempt":1,"max_retries":10,"retry_delay_ms":500,"error_status":500,"error":"server_error"}"#,
    ];
    let mut script = FakeEngine::default();
    for l in ok_until_work() {
        script = script.line(Duration::ZERO, &l);
    }
    for i in 0..10 {
        script = match i % 3 {
            1 => script.stderr(secs(50), chatter[1]),
            _ => script.line(secs(50), chatter[i % 3]),
        };
    }
    let result = fixture_lines("ok").last().unwrap().clone();
    let mut run = script.line(Duration::ZERO, &result).end(0).run();
    let end = drive(&mut run, &expect(), &windows(60, 60));
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn unrecognized_model_does_not_stop_the_run() {
    // The notice is one stderr line, before the first message.
    assert!(
        stderr_lines("unrecognized-model")
            .iter()
            .any(|l| l.contains("unrecognized_model"))
    );
    let mut run = FakeEngine::from_fixture("unrecognized-model").run();
    let end = drive(&mut run, &expect_model("glm-5.3-flash"), &wide());
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn the_forced_default_notice_is_not_an_error() {
    assert!(
        stderr_lines("permmode")
            .iter()
            .any(|l| l.contains("Permission mode forced to default"))
    );
    let (end, _) = run_fixture("permmode");
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn a_stderr_line_that_looks_like_a_403_retry_is_not_an_event() {
    // stderr is not the stream: whatever it says, it is activity and nothing else.
    let retry = fixture_lines("access-403")
        .into_iter()
        .find(|l| l.contains(r#""subtype":"api_retry""#))
        .unwrap();
    let lines = ok_until_work();
    let mut script = FakeEngine::default();
    for l in &lines {
        script = script.line(Duration::ZERO, l);
    }
    let result = fixture_lines("ok").last().unwrap().clone();
    let mut run = script
        .stderr(Duration::ZERO, &retry)
        .line(Duration::ZERO, &result)
        .end(0)
        .run();
    let end = drive(&mut run, &expect(), &wide());
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}

#[test]
fn an_api_error_after_work_fails() {
    let mut lines = ok_until_work();
    let capture = fixture_lines("access-403");
    lines.push(capture[index_of(&capture, r#""is_api_error_message":true"#)].clone());
    let (end, run) = drive_lines(&lines);
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Access)),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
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
    // The real 401 capture with its retry and error-message lines cut out: only the closing
    // result is left. Its text ("Invalid API key") says nothing, its status says 401.
    let capture = fixture_lines("auth-401");
    let lines = vec![
        capture[index_of(&capture, r#""subtype":"init""#)].clone(),
        capture.last().unwrap().clone(),
    ];
    let (end, run) = drive_lines(&lines);
    assert!(matches!(end, AttemptEnd::Failed(Failure::Auth)), "{end:?}");
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_worker_that_exits_before_a_result_crashed() {
    let script = FakeEngine::from_lines(&ok_until_work())
        .without_end()
        .end(3);
    let mut run = script.run();
    let end = drive(&mut run, &expect(), &wide());
    assert!(
        matches!(end, AttemptEnd::Crashed { code: 3, .. }),
        "{end:?}"
    );
    // The process is gone already: nothing to stop.
    assert_eq!(run.stops(), 0);
}

#[test]
fn an_error_result_of_no_known_class_is_a_crash() {
    let mut lines = ok_until_work();
    lines.push(r#"{"type":"result","is_error":true,"result":"boom"}"#.to_string());
    let (end, run) = drive_lines(&lines);
    assert!(
        matches!(&end, AttemptEnd::Crashed { text, .. } if text == "boom"),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_result_without_is_error_is_an_error() {
    let mut lines = ok_until_work();
    lines.push(r#"{"type":"result","result":"half done"}"#.to_string());
    let (end, _) = drive_lines(&lines);
    assert!(
        matches!(&end, AttemptEnd::Crashed { text, .. } if text == "half done"),
        "{end:?}"
    );
}

#[test]
fn an_error_result_of_a_known_class_fails() {
    let mut lines = ok_until_work();
    lines.push(
        r#"{"type":"result","is_error":true,"result":"Credit balance is too low"}"#.to_string(),
    );
    let (end, run) = drive_lines(&lines);
    assert!(
        matches!(end, AttemptEnd::Failed(Failure::Credit)),
        "{end:?}"
    );
    assert_eq!(run.stops(), 1);
}

#[test]
fn a_go_run_ignores_the_cost_of_the_result() {
    // The Go route reports a cost with `costBasis: unknown`; the caller of a Go run drops it.
    let mut run = FakeEngine::from_fixture("unrecognized-model").run();
    let end = drive(&mut run, &expect_model("glm-5.3-flash"), &wide());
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
    let end = drive(run.as_mut(), &expect(), &wide());
    assert!(matches!(end, AttemptEnd::Completed { .. }), "{end:?}");
}
