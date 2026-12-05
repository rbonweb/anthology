//! The OpenCode HTTP calls (Task 18) against the testkit server: the per-connection check call,
//! the provider-id listing and the Go usage read. The key and the provider ids below are test
//! data.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::failover::Failure;
use anthology_helper::http::{CheckResult, Endpoints, console_check, go_usage, list_provider_ids};
use anthology_helper::keyfile::{Secret, key_dir, read_key};
use anthology_testkit::http::{Route, TestServer};

const KEY: &str = "test-key-not-real-0123456789";

/// A key read through a real key file, as production reads it.
fn key(value: &str) -> Secret {
    let home = tempfile::tempdir().expect("home");
    let env = Env::default().with_os("HOME", home.path());
    let dir = key_dir(&env);
    fs::create_dir_all(&dir).expect("key dir");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("dir mode");
    let file = dir.join("k.env");
    fs::write(&file, format!("OPENCODE_API_KEY={value}\n")).expect("key file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("file mode");
    read_key(&env, "k.env", "OPENCODE_API_KEY").expect("read_key")
}

fn endpoints(server: &TestServer) -> Endpoints {
    Endpoints {
        console: server.url("/inference/anthropic"),
        go_usage: server.url("/inference/go/v1/usage"),
        proxy: None,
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
        ..Endpoints::default()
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
        ..Endpoints::default()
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
fn usage_keeps_each_windows_reset_time_and_status() {
    let server = TestServer::http();
    server.route(
        USAGE,
        Route::ok(
            br#"{"usage":{
                "monthly":{"percent":12,"resetsAt":"2026-12-31T00:00:00Z","status":"ok"},
                "rolling":{"percent":100,"resetsAt":"2026-12-05T18:00:00Z","status":"limited"},
                "weekly":{"percent":33.5,"status":"ok"}}}"#,
        ),
    );
    let u = go_usage(&endpoints(&server), &key(KEY)).expect("usage");
    let by_name = |n: &str| u.windows.iter().find(|w| w.name == n).expect(n).clone();
    let rolling = by_name("rolling");
    assert_eq!(rolling.resets_at.as_deref(), Some("2026-12-05T18:00:00Z"));
    assert_eq!(rolling.status.as_deref(), Some("limited"));
    assert!(rolling.exhausted());
    assert!(!by_name("monthly").exhausted());
    // A window with no reset time keeps none.
    assert_eq!(by_name("weekly").resets_at, None);
    assert!(!by_name("weekly").exhausted());
    // A window the reply does not name is not listed.
    assert_eq!(u.windows.len(), 3);
}

#[test]
fn a_window_is_exhausted_at_100_percent_or_in_a_status_that_is_not_ok() {
    let at = |percent: Option<f64>, status: Option<&str>| {
        anthology_helper::http::GoWindow {
            name: "rolling",
            percent,
            resets_at: None,
            status: status.map(str::to_string),
        }
        .exhausted()
    };
    assert!(at(Some(100.0), Some("ok")));
    assert!(at(Some(120.0), None));
    assert!(at(Some(10.0), Some("exceeded")));
    assert!(!at(Some(99.0), Some("OK")));
    assert!(!at(None, None));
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

// --- Redirects, body caps, https, retry-after and the proxy --------------------------------

const ESTABLISHED: &str = "HTTP/1.1 200 Connection established\r\n\r\n";

fn read_head(s: &mut std::net::TcpStream) -> String {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if s.read(&mut byte).unwrap_or(0) == 0 {
            break;
        }
        head.push(byte[0]);
    }
    String::from_utf8_lossy(&head).into_owned()
}

/// A one-connection proxy on localhost, as an HTTP proxy that tunnels with `CONNECT`: it answers
/// the `CONNECT` with `connect_reply` (or closes when `None`); after that, it answers the tunneled
/// request with `inner_reply` (or closes when `None`). It returns the request heads it saw.
fn fake_proxy(
    connect_reply: Option<String>,
    inner_reply: Option<String>,
) -> (u16, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    let seen = thread::spawn(move || {
        let (mut s, _) = listener.accept().expect("accept");
        let mut heads = vec![read_head(&mut s)];
        let Some(first) = connect_reply else {
            return heads;
        };
        let _ = s.write_all(first.as_bytes());
        let Some(second) = inner_reply else {
            return heads;
        };
        heads.push(read_head(&mut s));
        let _ = s.write_all(second.as_bytes());
        // Let the client finish sending (a POST body) before the close, so no reset eats the reply.
        let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
        let mut sink = [0u8; 1024];
        while s.read(&mut sink).unwrap_or(0) > 0 {}
        heads
    });
    (port, seen)
}

fn http_reply(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[test]
fn redirects_are_not_followed() {
    let server = TestServer::http();
    server.route(MESSAGES, Route::redirect(&server.url("/elsewhere")));
    server.route(USAGE, Route::redirect(&server.url("/elsewhere")));
    server.route("/elsewhere", Route::ok(b"{}"));
    let (got, _) = failure(check(&server));
    assert!(matches!(got, Failure::Down), "{got:?}");
    let err = go_usage(&endpoints(&server), &key(KEY)).expect_err("redirect");
    assert!(err.contains("302"), "{err}");
    let targets: Vec<String> = server.requests().into_iter().map(|r| r.path).collect();
    assert_eq!(targets, [MESSAGES, USAGE], "no request reached /elsewhere");
}

#[test]
fn a_good_check_does_not_read_the_reply_body() {
    // A reply that trickles one byte every 100 ms would take far longer than the call's own
    // timeout to read to the cap.
    let server = TestServer::http();
    server.route(
        MESSAGES,
        Route::ok(b"x").never_ending_with(1, Duration::from_millis(100)),
    );
    let started = Instant::now();
    assert!(matches!(check(&server), CheckResult::Ok));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_reply_body_is_cut_at_64_kib() {
    let good = br#"{"usage":{"rolling":{"percent":9,"resetsAt":"x","status":"ok"}}}"#;
    // Under the cap: the whole body is read.
    let under = [&b" ".repeat(60_000)[..], good].concat();
    let server = TestServer::http();
    server.route(USAGE, Route::ok(&under));
    let u = go_usage(&endpoints(&server), &key(KEY)).expect("under the cap");
    assert_eq!(u.rolling_pct, Some(9.0));
    // Over it: the JSON starts past the cap, so only blanks are read.
    let over = [&b" ".repeat(70_000)[..], good].concat();
    let server = TestServer::http();
    server.route(USAGE, Route::ok(&over));
    assert!(go_usage(&endpoints(&server), &key(KEY)).is_err());
}

#[test]
fn http_to_a_host_that_is_not_loopback_is_refused_without_a_request() {
    for base in [
        "http://example.invalid/inference/anthropic",
        "http://127.0.0.1.example.invalid/inference/anthropic",
        "http://127.0.0.1@example.invalid/inference/anthropic",
        "http://u:p@127.0.0.1/inference/anthropic",
        "ftp://127.0.0.1/inference/anthropic",
        "127.0.0.1/inference/anthropic",
    ] {
        let ep = Endpoints {
            console: base.into(),
            go_usage: format!("{base}/usage"),
            proxy: None,
        };
        let (got, detail) = failure(console_check(&ep, &key(KEY), "p", "claude-haiku-5-5"));
        assert!(matches!(got, Failure::Down), "{base}: {got:?}");
        assert!(detail.contains("not https"), "{base}: {detail}");
        let err = go_usage(&ep, &key(KEY)).expect_err("refused");
        assert!(err.contains("not https"), "{base}: {err}");
    }
}

#[test]
fn https_and_loopback_hosts_are_let_through() {
    // Nothing listens on port 1: the call fails to connect, not at the scheme check.
    for base in [
        "https://127.0.0.1:1/x",
        "http://127.0.0.1:1/x",
        "http://localhost:1/x",
        "http://[::1]:1/x",
        "HTTPS://127.0.0.1:1/x",
    ] {
        let ep = Endpoints {
            console: base.into(),
            go_usage: base.into(),
            proxy: None,
        };
        let (_, detail) = failure(console_check(&ep, &key(KEY), "p", "m"));
        assert!(!detail.contains("not https"), "{base}: {detail}");
    }
}

#[test]
fn quota_honors_retry_after() {
    let server = TestServer::http();
    server.route(
        MESSAGES,
        Route::with_status(429, br#"{"error":{"message":"Slow down"}}"#)
            .header("retry-after", "120"),
    );
    let (got, _) = failure(check(&server));
    match got {
        Failure::Quota { resets_at: Some(t) } => assert!(t.contains('T'), "{t}"),
        other => panic!("expected a quota with a reset time, got {other:?}"),
    }
}

#[test]
fn classification_never_sees_the_key() {
    // A key that holds a classifier word, echoed by the server: the redacted text decides.
    let quota_key = "quota-key-not-real-0123456789";
    let server = TestServer::http();
    let body = format!("bad key {quota_key}");
    server.route(MESSAGES, Route::with_status(500, body.as_bytes()));
    let r = console_check(&endpoints(&server), &key(quota_key), "p", "m");
    let (got, detail) = failure(r);
    assert!(matches!(got, Failure::Down), "{got:?}");
    assert!(!detail.contains(quota_key), "{detail}");
}

#[test]
fn the_proxy_is_used_when_set() {
    let usage = r#"{"usage":{"rolling":{"percent":5,"resetsAt":"x","status":"ok"}}}"#;
    let tunnel = || Some(ESTABLISHED.to_string());
    let (port, seen) = fake_proxy(tunnel(), Some(http_reply("200 OK", usage)));
    // The target is a port nothing listens on: only the proxy can answer.
    let ep = Endpoints {
        console: "http://127.0.0.1:1/inference/anthropic".into(),
        go_usage: "http://127.0.0.1:1/inference/go/v1/usage".into(),
        proxy: Some(format!("http://127.0.0.1:{port}")),
    };
    let u = go_usage(&ep, &key(KEY)).expect("through the proxy");
    assert_eq!(u.rolling_pct, Some(5.0));
    let heads = seen.join().expect("proxy thread");
    assert!(
        heads[0].starts_with("CONNECT 127.0.0.1:1 HTTP/1.1"),
        "{heads:?}"
    );
    assert!(
        heads[1].starts_with("GET /inference/go/v1/usage HTTP/1.1"),
        "{heads:?}"
    );
    let (port, seen) = fake_proxy(tunnel(), Some(http_reply("200 OK", "{}")));
    let ep = Endpoints {
        proxy: Some(format!("http://127.0.0.1:{port}")),
        ..ep
    };
    assert!(matches!(
        console_check(&ep, &key(KEY), "p", "m"),
        CheckResult::Ok
    ));
    let heads = seen.join().expect("proxy thread");
    assert!(
        heads[1].starts_with("POST /inference/anthropic/v1/messages HTTP/1.1"),
        "{heads:?}"
    );
}

#[test]
fn a_proxy_url_with_credentials_never_shows_up_in_an_error() {
    const SECRET: &str = "proxy-pass-not-real-77";
    let creds = format!("proxyuser:{SECRET}");
    let replies = [
        None,
        Some(http_reply("407 Proxy Authentication Required", "")),
        Some(http_reply(
            "502 Bad Gateway",
            &format!("proxy {creds} failed"),
        )),
        Some(ESTABLISHED.to_string()),
    ];
    for reply in replies {
        let (port, seen) = fake_proxy(reply, None);
        let ep = Endpoints {
            console: "http://127.0.0.1:1/inference/anthropic".into(),
            go_usage: "http://127.0.0.1:1/inference/go/v1/usage".into(),
            proxy: Some(format!("http://{creds}@127.0.0.1:{port}")),
        };
        let (_, detail) = failure(console_check(&ep, &key(KEY), "p", "m"));
        let _ = seen.join();
        assert!(!detail.contains(SECRET), "{detail}");
        assert!(!detail.contains(&creds), "{detail}");
        // The usage read, against a fresh proxy that hangs up.
        let (port, seen) = fake_proxy(None, None);
        let ep = Endpoints {
            proxy: Some(format!("http://{creds}@127.0.0.1:{port}")),
            ..ep
        };
        let err = go_usage(&ep, &key(KEY)).expect_err("proxy hangs up");
        let _ = seen.join();
        assert!(!err.contains(SECRET), "{err}");
        assert!(!format!("{ep:?}").contains(SECRET), "Debug of Endpoints");
    }
    // A reply that echoes the proxy credentials (through the tunnel) is redacted as well.
    let echo = http_reply("500 Oops", &format!("seen {creds} and http://{creds}@host"));
    let (port, seen) = fake_proxy(Some(ESTABLISHED.to_string()), Some(echo));
    let ep = Endpoints {
        console: "http://127.0.0.1:1/inference/anthropic".into(),
        go_usage: String::new(),
        proxy: Some(format!("http://{creds}@127.0.0.1:{port}")),
    };
    let (_, detail) = failure(console_check(&ep, &key(KEY), "p", "m"));
    let _ = seen.join();
    assert!(detail.contains("[redacted]"), "{detail}");
    assert!(!detail.contains(SECRET), "{detail}");
}

#[test]
fn a_proxy_setting_that_is_not_a_url_is_an_error_without_echoing_it() {
    const SECRET: &str = "proxy-pass-not-real-77";
    let ep = Endpoints {
        proxy: Some(format!("http://proxyuser:{SECRET}@[::1")),
        ..Endpoints::default()
    };
    let (got, detail) = failure(console_check(&ep, &key(KEY), "p", "m"));
    assert!(matches!(got, Failure::Down), "{got:?}");
    assert!(detail.contains("proxy"), "{detail}");
    assert!(!detail.contains(SECRET), "{detail}");
    let err = go_usage(&ep, &key(KEY)).expect_err("bad proxy");
    assert!(!err.contains(SECRET), "{err}");
}
