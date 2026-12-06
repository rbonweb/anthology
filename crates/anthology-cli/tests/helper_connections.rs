//! `anthology helper connections` as a program, in a sandboxed home. The check call goes to a
//! fake endpoint on localhost (`ANTHOLOGY_HELPER_TEST_CONSOLE`, read only in debug builds); the
//! key and the connection ids below are test data, and no real key file is ever read.
#![forbid(unsafe_code)]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

use anthology_core::Env;
use anthology_helper::config::{self, Connection};
use anthology_pycompat::json::{self, Value};

const BIN: &str = env!("CARGO_BIN_EXE_anthology");
const KEY: &str = "test-key-not-real-0123456789";
const NO_LISTING: &str =
    "Console lists no connections; type the provider ids from the Console page";

struct Sandbox {
    dir: tempfile::TempDir,
}

fn conn(id: &str, enabled: bool) -> Connection {
    Connection {
        id: id.to_string(),
        label: format!("label {id}"),
        enabled,
    }
}

impl Sandbox {
    /// A home with a key file and a config holding `connections`.
    fn new(connections: Vec<Connection>) -> Sandbox {
        let dir = tempfile::tempdir().expect("tmp");
        let key_dir = dir.path().join(".config").join("anthology-helper");
        std::fs::create_dir_all(&key_dir).expect("key dir");
        std::fs::set_permissions(&key_dir, std::fs::Permissions::from_mode(0o700)).expect("mode");
        let key_file = key_dir.join("test.env");
        std::fs::write(&key_file, format!("OPENCODE_KEY={KEY}\n")).expect("key file");
        std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600)).expect("mode");
        let cfg = config::defaults("test.env", "OPENCODE_KEY", connections, false);
        let env = Env::default().with_os("HOME", dir.path());
        config::save(&env, &cfg).expect("save config");
        Sandbox { dir }
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// The exit code, stdout and stderr of one run.
    fn run_raw(&self, args: &[&str], console: Option<&str>) -> (i32, String, String) {
        let mut cmd = Command::new(BIN);
        cmd.arg("helper")
            .arg("connections")
            .args(args)
            .env_clear()
            .env("HOME", self.home())
            .env("PATH", "/usr/bin:/bin")
            .current_dir(self.home())
            .stdin(Stdio::null());
        if let Some(url) = console {
            cmd.env("ANTHOLOGY_HELPER_TEST_CONSOLE", url);
        }
        let out = cmd.output().expect("run anthology");
        (
            out.status.code().expect("exit code"),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    fn run(&self, args: &[&str], console: Option<&str>) -> (i32, Value) {
        let (code, stdout, stderr) = self.run_raw(args, console);
        let doc = json::loads(&stdout)
            .unwrap_or_else(|_| panic!("stdout is not JSON: {stdout:?} (stderr: {stderr})"));
        (code, doc)
    }

    /// The text of a file in the helper's state folder.
    #[cfg(debug_assertions)]
    fn state(&self, name: &str) -> String {
        let path = self.home().join(".claude/anthology/helper").join(name);
        std::fs::read_to_string(&path).unwrap_or_default()
    }

    fn ids(&self) -> Vec<(String, bool)> {
        let (code, doc) = self.run(&["list"], None);
        assert_eq!(code, 0, "{doc:?}");
        listed(&doc)
            .iter()
            .map(|c| (str_of(c, "id"), bool_of(c, "enabled")))
            .collect()
    }
}

fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.as_object()
        .and_then(|o| o.get(key))
        .unwrap_or_else(|| panic!("no {key:?} in {v:?}"))
}

fn str_of(v: &Value, key: &str) -> String {
    field(v, key)
        .as_str()
        .unwrap_or_else(|| panic!("{key:?} is not a string in {v:?}"))
        .to_string()
}

fn bool_of(v: &Value, key: &str) -> bool {
    field(v, key)
        .as_bool()
        .unwrap_or_else(|| panic!("{key:?} is not a bool in {v:?}"))
}

fn listed(doc: &Value) -> &Vec<Value> {
    field(doc, "connections").as_array().expect("array")
}

fn ids_only(sandbox: &Sandbox) -> Vec<String> {
    sandbox.ids().into_iter().map(|(id, _)| id).collect()
}

#[test]
fn add_move_disable_and_remove_keep_order() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    for id in ["b", "c"] {
        let (code, doc) = sb.run(&["add", id, "--label", &format!("label {id}")], None);
        assert_eq!(code, 0, "{doc:?}");
        assert!(bool_of(&doc, "ok"));
    }
    assert_eq!(
        sb.ids(),
        [("a".into(), true), ("b".into(), true), ("c".into(), true)]
    );
    let (_, doc) = sb.run(&["list"], None);
    assert_eq!(str_of(&listed(&doc)[2], "label"), "label c");

    let (code, doc) = sb.run(&["move", "c", "1"], None);
    assert_eq!(code, 0, "{doc:?}");
    assert_eq!(ids_only(&sb), ["c", "a", "b"]);

    let (code, _) = sb.run(&["disable", "a"], None);
    assert_eq!(code, 0);
    let (code, _) = sb.run(&["remove", "b"], None);
    assert_eq!(code, 0);
    assert_eq!(sb.ids(), [("c".into(), true), ("a".into(), false)]);

    let (code, _) = sb.run(&["enable", "a"], None);
    assert_eq!(code, 0);
    assert_eq!(sb.ids(), [("c".into(), true), ("a".into(), true)]);

    // A position outside the list and an id that is not listed are refused; nothing moves.
    let (code, doc) = sb.run(&["move", "c", "3"], None);
    assert_eq!(code, 1, "{doc:?}");
    assert!(!bool_of(&doc, "ok"));
    let (code, doc) = sb.run(&["move", "c", "0"], None);
    assert_eq!(code, 1, "{doc:?}");
    let (code, doc) = sb.run(&["remove", "nope"], None);
    assert_eq!(code, 1, "{doc:?}");
    assert_eq!(ids_only(&sb), ["c", "a"]);
}

#[test]
fn a_bad_id_is_refused() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    for bad in ["bad id", "-lead", "a/b", ""] {
        let (code, doc) = sb.run(&["add", bad, "--label", "x"], None);
        assert_eq!(code, 1, "{bad:?}: {doc:?}");
        assert!(!bool_of(&doc, "ok"));
        assert!(str_of(&doc, "error").contains("connection id"), "{doc:?}");
    }
    // A repeat of a listed id is refused too, and the file is untouched.
    let (code, doc) = sb.run(&["add", "a", "--label", "again"], None);
    assert_eq!(code, 1, "{doc:?}");
    assert!(str_of(&doc, "error").contains("already"), "{doc:?}");
    assert_eq!(sb.ids(), [("a".into(), true)]);
}

#[test]
fn the_last_enabled_connection_cannot_be_disabled() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    let (code, doc) = sb.run(&["disable", "a"], None);
    assert_eq!(code, 1, "{doc:?}");
    assert!(
        str_of(&doc, "error").contains("need an enabled connection"),
        "{doc:?}"
    );
    assert_eq!(sb.ids(), [("a".into(), true)]);
}

#[test]
fn a_missing_config_or_bad_arguments_fail_with_json() {
    let dir = tempfile::tempdir().expect("tmp");
    let out = Command::new(BIN)
        .args(["helper", "connections", "list"])
        .env_clear()
        .env("HOME", dir.path())
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .output()
        .expect("run anthology");
    assert_eq!(out.status.code(), Some(1));
    let doc = json::loads(&String::from_utf8_lossy(&out.stdout)).expect("json");
    assert!(!bool_of(&doc, "ok"));
    assert!(str_of(&doc, "error").contains("no helper config"));

    let sb = Sandbox::new(vec![conn("a", true)]);
    for args in [
        &["add", "b"][..],
        &["frobnicate"],
        &[],
        &["move", "a", "one"],
        &["remove"],
    ] {
        let (code, doc) = sb.run(args, None);
        assert_eq!(code, 1, "{args:?}: {doc:?}");
        assert!(!bool_of(&doc, "ok"));
    }
    assert_eq!(sb.ids(), [("a".into(), true)]);
}

#[test]
fn discover_reports_that_the_console_lists_no_connections_and_changes_nothing() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    // It does not read the key file, so it answers the same with no key file at all.
    std::fs::remove_file(sb.home().join(".config/anthology-helper/test.env")).expect("rm");
    for args in [&["discover"][..], &["discover", "--add"]] {
        let (code, doc) = sb.run(args, None);
        assert_eq!(code, 1, "{args:?}: {doc:?}");
        assert!(!bool_of(&doc, "ok"));
        assert_eq!(str_of(&doc, "error"), NO_LISTING);
    }
    assert_eq!(sb.ids(), [("a".into(), true)]);
}

#[test]
fn changes_made_at_the_same_time_lose_nothing() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    let ids: Vec<String> = (0..8).map(|i| format!("p{i}")).collect();
    std::thread::scope(|scope| {
        for id in &ids {
            let sb = &sb;
            scope.spawn(move || {
                let (code, doc) = sb.run(&["add", id, "--label", id], None);
                assert_eq!(code, 0, "{doc:?}");
            });
        }
    });
    let mut got: Vec<String> = ids_only(&sb);
    assert_eq!(got.remove(0), "a");
    got.sort();
    assert_eq!(got, ids);
}

/// The tests below send the fake key to a fake console through
/// `ANTHOLOGY_HELPER_TEST_CONSOLE`, which only a debug build reads. A release build would send
/// the key to the real console, so these tests do not exist there.
#[cfg(debug_assertions)]
mod fake_console {
    use super::*;
    use anthology_testkit::http::{Route, TestServer};

    const MESSAGES: &str = "/inference/anthropic/v1/messages";

    /// The timing bounds grow by `ANTHOLOGY_PERF_FACTOR`, a whole number of at least 1.
    fn perf_factor() -> u64 {
        std::env::var("ANTHOLOGY_PERF_FACTOR")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .filter(|n| *n >= 1)
            .unwrap_or(1)
    }

    fn failed_of<'a>(doc: &'a Value, id: &str) -> &'a Value {
        let c = listed(doc)
            .iter()
            .find(|c| str_of(c, "id") == id)
            .unwrap_or_else(|| panic!("{id} not listed"));
        field(c, "failed")
    }

    #[test]
    fn check_deletes_the_session_start_cache() {
        let sb = Sandbox::new(vec![conn("a", true)]);
        let server = TestServer::http();
        server.route(MESSAGES, Route::ok(br#"{"type":"message","content":[]}"#));
        let cache = sb
            .home()
            .join(".claude/anthology/helper/session-check.json");
        std::fs::write(&cache, "{}").expect("cache");
        let (code, doc) = sb.run(&["check"], Some(&server.url("/inference/anthropic")));
        assert_eq!(code, 0, "{doc:?}");
        assert!(!cache.exists(), "the next session start asks again");
    }

    #[test]
    fn check_marks_and_clears() {
        let sb = Sandbox::new(vec![conn("a", true), conn("b", true), conn("off", false)]);
        let server = TestServer::http();
        let console = server.url("/inference/anthropic");
        server.route(
        MESSAGES,
        Route::with_status(
            401,
            br#"{"type":"error","error":{"type":"authentication_error","message":"Invalid credential"}}"#,
        ),
    );

        // A refusal marks every enabled connection, in config order; the disabled one is not asked.
        let (code, doc) = sb.run(&["check"], Some(&console));
        assert_eq!(code, 0, "{doc:?}");
        let results = field(&doc, "results").as_array().expect("results");
        let order: Vec<String> = results.iter().map(|r| str_of(r, "id")).collect();
        assert_eq!(order, ["a", "b"]);
        assert!(results.iter().all(|r| !bool_of(r, "ok")), "{doc:?}");
        assert_eq!(server.requests().len(), 2);
        // The row carries the word and the server's detail; the stored mark is the bare word.
        assert_eq!(str_of(&results[0], "reason"), "auth");
        assert!(str_of(&results[0], "detail").contains("401"), "{doc:?}");

        let (_, doc) = sb.run(&["list"], None);
        for id in ["a", "b"] {
            let failed = failed_of(&doc, id);
            assert_eq!(str_of(failed, "reason"), "auth", "{id}");
            assert!(field(failed, "ts").as_i64().is_some_and(|t| t > 0));
        }
        assert!(failed_of(&doc, "off").is_null());

        // A pass on one named connection clears only its mark.
        server.route(MESSAGES, Route::ok(br#"{"type":"message","content":[]}"#));
        let (code, doc) = sb.run(&["check", "a"], Some(&console));
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(field(&doc, "results").as_array().expect("results").len(), 1);
        let (_, doc) = sb.run(&["list"], None);
        assert!(failed_of(&doc, "a").is_null());
        assert!(!failed_of(&doc, "b").is_null());

        // A full check clears the rest.
        let (code, doc) = sb.run(&["check"], Some(&console));
        assert_eq!(code, 0, "{doc:?}");
        let (_, doc) = sb.run(&["list"], None);
        assert!(failed_of(&doc, "b").is_null());

        // An id that is not listed is refused.
        let (code, doc) = sb.run(&["check", "nope"], Some(&console));
        assert_eq!(code, 1, "{doc:?}");
    }

    #[test]
    fn checks_run_at_the_same_time_and_report_in_config_order() {
        let ids = ["d", "c", "b", "a"];
        let sb = Sandbox::new(ids.iter().map(|id| conn(id, true)).collect());
        // The server holds each request for 1.5 s before it answers, so the four calls take 1.5 s
        // at the same time and 6 s one after another. The client does not read a 200 body, so the
        // delay comes before the status line. The delay and the bound both grow with
        // ANTHOLOGY_PERF_FACTOR, so a slow machine keeps the gap between the two.
        let factor = perf_factor();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let serve = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let mut handlers = Vec::new();
            for _ in 0..ids.len() {
                let (mut s, _) = listener.accept().expect("accept");
                handlers.push(std::thread::spawn(move || {
                    let mut raw = Vec::new();
                    let mut buf = [0u8; 4096];
                    loop {
                        let n = s.read(&mut buf).expect("read");
                        raw.extend_from_slice(&buf[..n]);
                        if n == 0 || raw.ends_with(b"}") {
                            break;
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(1500 * factor));
                    s.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .expect("write");
                }));
            }
            for h in handlers {
                h.join().expect("handler");
            }
        });
        let started = std::time::Instant::now();
        let console = format!("http://127.0.0.1:{port}/inference/anthropic");
        let (code, doc) = sb.run(&["check"], Some(&console));
        let took = started.elapsed();
        serve.join().expect("server thread");
        assert_eq!(code, 0, "{doc:?}");
        assert!(
            took.as_secs_f64() < 4.0 * factor as f64,
            "the checks ran one after another: {took:?}"
        );
        let results = field(&doc, "results").as_array().expect("results");
        let order: Vec<String> = results.iter().map(|r| str_of(r, "id")).collect();
        assert_eq!(order, ids);
    }

    #[test]
    fn check_without_a_key_file_fails_and_names_no_key() {
        let sb = Sandbox::new(vec![conn("a", true)]);
        std::fs::remove_file(sb.home().join(".config/anthology-helper/test.env")).expect("rm");
        let (code, doc) = sb.run(&["check"], Some("http://127.0.0.1:9"));
        assert_eq!(code, 1, "{doc:?}");
        assert!(str_of(&doc, "error").contains("key file"), "{doc:?}");
    }

    #[test]
    fn a_down_result_leaves_the_marks_alone() {
        let sb = Sandbox::new(vec![conn("a", true), conn("b", true)]);
        let server = TestServer::http();
        let console = server.url("/inference/anthropic");
        let refused = br#"{"type":"error","error":{"type":"authentication_error","message":"Invalid credential"}}"#;
        server.route(MESSAGES, Route::with_status(401, refused));
        let (code, _) = sb.run(&["check", "a"], Some(&console));
        assert_eq!(code, 0);
        let before = sb.state("connections-state.json");
        assert!(before.contains("auth"), "{before}");

        // A 5xx is reported in the row, and the earlier mark is neither replaced nor cleared;
        // the connection that had none gets none.
        server.route(MESSAGES, Route::with_status(503, b"upstream is down"));
        let (code, doc) = sb.run(&["check"], Some(&console));
        assert_eq!(code, 0, "{doc:?}");
        let results = field(&doc, "results").as_array().expect("results");
        assert_eq!(results.len(), 2);
        for row in results {
            assert!(!bool_of(row, "ok"), "{doc:?}");
            assert_eq!(str_of(row, "reason"), "down");
            assert!(str_of(row, "detail").contains("503"), "{doc:?}");
        }
        assert_eq!(sb.state("connections-state.json"), before);
        let (_, doc) = sb.run(&["list"], None);
        assert_eq!(str_of(failed_of(&doc, "a"), "reason"), "auth");
        assert!(failed_of(&doc, "b").is_null());

        // A quota answer, unlike a down one, does set a mark (the bare word).
        server.route(MESSAGES, Route::with_status(429, b"{}"));
        let (code, _) = sb.run(&["check", "b"], Some(&console));
        assert_eq!(code, 0);
        let (_, doc) = sb.run(&["list"], None);
        assert_eq!(str_of(failed_of(&doc, "b"), "reason"), "quota");
    }

    #[test]
    fn the_key_never_leaves_the_check_even_when_the_server_echoes_it() {
        let sb = Sandbox::new(vec![conn("a", true), conn("b", true)]);
        let server = TestServer::http();
        let echo = format!(
            r#"{{"type":"error","error":{{"type":"authentication_error","message":"bad key {KEY} sent"}}}}"#
        );
        server.route(MESSAGES, Route::with_status(401, echo.as_bytes()));
        let (code, stdout, stderr) =
            sb.run_raw(&["check"], Some(&server.url("/inference/anthropic")));
        assert_eq!(code, 0, "{stdout} {stderr}");
        // The echo reached the program and came out replaced, so the absence below means
        // something.
        assert!(stdout.contains("[redacted]"), "{stdout}");
        for (what, text) in [
            ("stdout", stdout),
            ("stderr", stderr),
            ("connections-state.json", sb.state("connections-state.json")),
            ("config.json", sb.state("config.json")),
        ] {
            assert!(!text.contains(KEY), "{what} holds the key");
        }
        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        for r in &requests {
            assert_eq!(r.header("x-api-key"), Some(KEY));
        }
    }

    #[test]
    fn each_check_asks_for_its_own_provider_and_the_default_model() {
        let sb = Sandbox::new(vec![conn("prov-a", true), conn("prov-b", true)]);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let capture = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let mut seen = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = listener.accept().expect("accept");
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                // The head and the body arrive within a few reads; stop once the JSON closes.
                loop {
                    let n = s.read(&mut buf).expect("read");
                    raw.extend_from_slice(&buf[..n]);
                    if n == 0 || raw.ends_with(b"}") {
                        break;
                    }
                }
                s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                    .expect("write");
                seen.push(String::from_utf8_lossy(&raw).into_owned());
            }
            seen
        });
        let console = format!("http://127.0.0.1:{port}/inference/anthropic");
        let (code, doc) = sb.run(&["check"], Some(&console));
        assert_eq!(code, 0, "{doc:?}");
        let seen = capture.join().expect("capture thread");
        for raw in &seen {
            assert!(
                raw.starts_with("POST /inference/anthropic/v1/messages HTTP/1.1"),
                "{raw}"
            );
            assert!(
                raw.to_ascii_lowercase()
                    .contains(&format!("x-api-key: {KEY}")),
                "{raw}"
            );
        }
        for id in ["prov-a", "prov-b"] {
            let want = format!(r#""model":"{id}/claude-haiku-5-5""#);
            assert!(
                seen.iter().any(|raw| raw.contains(&want)),
                "{want}: {seen:?}"
            );
        }
    }
}
