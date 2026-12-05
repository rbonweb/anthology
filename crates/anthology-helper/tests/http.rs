//! The OpenCode HTTP calls (Task 18) against the testkit server: the per-connection check call,
//! the provider-id listing and the Go usage read. The key and the provider ids below are test
//! data.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use anthology_helper::http::{
    CheckResult, Endpoints, Failure, Secret, console_check, go_usage, list_provider_ids,
};
use anthology_testkit::http::{Route, TestServer};

const KEY: &str = "test-key-not-real-0123456789";

// SWAP(Task 10): build the key through `keyfile::read_key` on a temp key file.
fn key(value: &str) -> Secret {
    Secret::new(value)
}

fn endpoints(server: &TestServer) -> Endpoints {
    Endpoints {
        console: server.url("/inference/anthropic"),
        go_usage: server.url("/inference/go/v1/usage"),
    }
}

const MESSAGES: &str = "/inference/anthropic/v1/messages";
const USAGE: &str = "/inference/go/v1/usage";

fn check(server: &TestServer) -> CheckResult {
    console_check(
        &endpoints(server),
        &key(KEY),
        "console-test",
        "claude-haiku-5-5",
    )
}

fn failure(r: CheckResult) -> (Failure, String) {
    match r {
        CheckResult::Failed { failure, detail } => (failure, detail),
        CheckResult::Ok => panic!("expected a failed check, got Ok"),
    }
}

#[test]
fn a_good_check_is_ok() {
    let server = TestServer::http();
    server.route(
        MESSAGES,
        Route::ok(br#"{"id":"msg_1","type":"message","role":"assistant","content":[]}"#),
    );
    assert!(matches!(check(&server), CheckResult::Ok));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn the_check_posts_one_token_with_the_pinned_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let seen = thread::spawn(move || {
        let (mut s, _) = listener.accept().expect("accept");
        let mut raw = Vec::new();
        let mut buf = [0u8; 4096];
        // The head and the whole body arrive within a few reads; stop once the JSON closes.
        loop {
            let n = s.read(&mut buf).expect("read");
            raw.extend_from_slice(&buf[..n]);
            if n == 0 || raw.ends_with(b"}") {
                break;
            }
        }
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
            .expect("write");
        String::from_utf8_lossy(&raw).into_owned()
    });
    let ep = Endpoints {
        console: format!("http://127.0.0.1:{port}/inference/anthropic"),
        go_usage: String::new(),
    };
    let r = console_check(&ep, &key(KEY), "console-test", "claude-haiku-5-5");
    assert!(matches!(r, CheckResult::Ok), "{r:?}");
    let raw = seen.join().expect("capture thread");
    let lower = raw.to_ascii_lowercase();
    assert!(
        raw.starts_with("POST /inference/anthropic/v1/messages HTTP/1.1"),
        "{raw}"
    );
    assert!(lower.contains(&format!("x-api-key: {}", KEY.to_ascii_lowercase())));
    assert!(lower.contains("anthropic-version: 2023-06-01"));
    assert!(lower.contains("content-type: application/json"));
    assert!(raw.contains(r#""max_tokens":1"#), "{raw}");
    assert!(
        raw.contains(r#""model":"console-test/claude-haiku-5-5""#),
        "{raw}"
    );
}

#[test]
fn credit_403_and_401_bodies_map_to_their_failures() {
    type Want = fn(&Failure) -> bool;
    let cases: [(u16, &[u8], Want); 6] = [
        (
            401,
            br#"{"type":"error","error":{"type":"authentication_error","message":"Invalid credential"}}"#,
            |f| matches!(f, Failure::Auth),
        ),
        (
            403,
            br#"{"type":"error","error":{"type":"permission_error","message":"Model access is disabled. Change model access at https://opencode.ai/console/x/models."}}"#,
            |f| matches!(f, Failure::Access),
        ),
        (
            400,
            br#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the API."}}"#,
            |f| matches!(f, Failure::Credit),
        ),
        (
            429,
            br#"{"type":"error","error":{"type":"rate_limit_error","message":"Slow down"}}"#,
            |f| matches!(f, Failure::Quota { .. }),
        ),
        (
            400,
            br#"{"type":"error","error":{"type":"api_error","message":"Upstream request failed: Model is unavailable."}}"#,
            |f| matches!(f, Failure::Down),
        ),
        (500, b"upstream broke", |f| matches!(f, Failure::Down)),
    ];
    for (status, body, want) in cases {
        let server = TestServer::http();
        server.route(MESSAGES, Route::with_status(status, body));
        let (got, detail) = failure(check(&server));
        assert!(want(&got), "{status}: got {got:?} ({detail})");
    }
}

#[test]
fn a_server_that_is_not_there_is_down() {
    let port = {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        l.local_addr().expect("addr").port()
    };
    let ep = Endpoints {
        console: format!("http://127.0.0.1:{port}/inference/anthropic"),
        go_usage: String::new(),
    };
    let (got, detail) = failure(console_check(&ep, &key(KEY), "p", "claude-haiku-5-5"));
    assert!(matches!(got, Failure::Down), "{got:?}");
    assert!(!detail.is_empty());
}

#[test]
fn the_key_never_appears_in_detail() {
    // The server echoes the auth header in its body, as JSON and as plain text.
    let json_echo = format!(
        r#"{{"type":"error","error":{{"type":"authentication_error","message":"bad credential {KEY} for x-api-key: {KEY}"}}}}"#
    );
    let text_echo = format!("rejected x-api-key: {KEY} (again {KEY})");
    for (status, body) in [(401, json_echo), (500, text_echo)] {
        let server = TestServer::http();
        server.route(MESSAGES, Route::with_status(status, body.as_bytes()));
        let (_, detail) = failure(check(&server));
        assert!(!detail.contains(KEY), "{detail}");
        assert!(detail.contains("[redacted]"), "{detail}");
    }
}

#[test]
fn a_key_on_the_edge_of_the_cut_is_still_redacted() {
    // The key starts a little before the cut, wherever the cut falls: a cut made before the
    // redaction would leave a prefix of it.
    for lead in 150..200 {
        let body = format!("{}{KEY}", "a".repeat(lead));
        let server = TestServer::http();
        server.route(MESSAGES, Route::with_status(500, body.as_bytes()));
        let (_, detail) = failure(check(&server));
        assert!(!detail.contains("test-"), "{lead}: {detail}");
        assert!(detail.chars().count() <= 200, "{lead}");
    }
}

#[test]
fn detail_holds_at_most_200_characters() {
    let server = TestServer::http();
    server.route(
        MESSAGES,
        Route::with_status(500, "é".repeat(5000).as_bytes()),
    );
    let (_, detail) = failure(check(&server));
    assert_eq!(detail.chars().count(), 200);
}

#[test]
fn provider_ids_cannot_be_listed() {
    // R2: the models list holds only bare ids, so the ids are typed by the user. No call is made.
    let server = TestServer::http();
    server.route(
        "/inference/anthropic/v1/models",
        Route::ok(br#"{"data":[{"id":"glm-5.3-flash"},{"id":"kimi-k3"}]}"#),
    );
    let got = list_provider_ids(&endpoints(&server), &key(KEY));
    assert_eq!(
        got,
        Err("Console lists no connections; type the provider ids from the Console page".into())
    );
    assert!(server.requests().is_empty());
}

#[test]
fn usage_reads_the_three_windows() {
    let server = TestServer::http();
    server.route(
        USAGE,
        Route::ok(
            br#"{"usage":{
                "monthly":{"percent":12,"resetsAt":"2026-12-31T00:00:00Z","status":"ok"},
                "rolling":{"percent":54,"resetsAt":"2026-12-05T18:00:00Z","status":"ok"},
                "weekly":{"percent":33.5,"resetsAt":"2026-12-07T00:00:00Z","status":"ok"}}}"#,
        ),
    );
    let u = go_usage(&endpoints(&server), &key(KEY)).expect("usage");
    assert_eq!(u.rolling_pct, Some(54.0));
    assert_eq!(u.weekly_pct, Some(33.5));
    assert_eq!(u.monthly_pct, Some(12.0));
    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "GET");
    assert_eq!(
        reqs[0].header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
}

#[test]
fn a_missing_window_is_none() {
    let server = TestServer::http();
    server.route(
        USAGE,
        Route::ok(br#"{"usage":{"rolling":{"percent":7,"resetsAt":"x","status":"ok"}}}"#),
    );
    let u = go_usage(&endpoints(&server), &key(KEY)).expect("usage");
    assert_eq!(u.rolling_pct, Some(7.0));
    assert_eq!(u.weekly_pct, None);
    assert_eq!(u.monthly_pct, None);
}

#[test]
fn a_refused_usage_read_is_an_error_without_the_key() {
    let server = TestServer::http();
    let body = format!(r#"{{"error":"bad bearer {KEY}"}}"#);
    server.route(USAGE, Route::with_status(401, body.as_bytes()));
    let err = go_usage(&endpoints(&server), &key(KEY)).expect_err("refused");
    assert!(err.contains("401"), "{err}");
    assert!(!err.contains(KEY), "{err}");
}

#[test]
fn a_usage_reply_in_another_shape_is_an_error() {
    for body in [&b"not json"[..], br#"{"nope":1}"#, br#"{"usage":[]}"#] {
        let server = TestServer::http();
        server.route(USAGE, Route::ok(body));
        let err = go_usage(&endpoints(&server), &key(KEY)).expect_err("shape");
        assert!(!err.contains(KEY), "{err}");
    }
}
