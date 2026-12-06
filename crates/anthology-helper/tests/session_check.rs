//! The session-start check of Console Haiku: which sentence it gives, the 4-second limit, the
//! 30-minute cache and the marks. The Console is a scripted local server; the key and the
//! provider ids are test data.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::config::{self, Connection, Role};
use anthology_helper::http::Endpoints;
use anthology_helper::keyfile::key_dir;
use anthology_helper::session_check::{self, CACHE_SECS};
use anthology_helper::status;

const KEY: &str = "test-key-not-real-0123456789";
const LIMIT: Duration = Duration::from_secs(4);
const NOW: i64 = 1_800_000_000;

struct Reply {
    status: u16,
    body: String,
    delay: Duration,
}

fn reply(status: u16, body: &str) -> Reply {
    Reply {
        status,
        body: body.to_string(),
        delay: Duration::ZERO,
    }
}

/// A Console that answers the n-th call with the n-th reply (the last one repeats) and keeps
/// every request it got, head and body.
struct Console {
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Console {
    fn new(replies: Vec<Reply>) -> Console {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("addr").port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, st) = (Arc::clone(&seen), Arc::clone(&stop));
        let thread = thread::spawn(move || {
            while !st.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let n = s.lock().expect("seen").len();
                        let r = &replies[n.min(replies.len() - 1)];
                        serve(stream, r, &s, &st);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Console {
            port,
            seen,
            stop,
            thread: Some(thread),
        }
    }

    fn endpoints(&self) -> Endpoints {
        Endpoints {
            console: format!("http://127.0.0.1:{}/inference/anthropic", self.port),
            ..Endpoints::default()
        }
    }

    fn requests(&self) -> Vec<String> {
        self.seen.lock().expect("seen").clone()
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn serve(mut s: TcpStream, r: &Reply, seen: &Mutex<Vec<String>>, stop: &AtomicBool) {
    s.set_nonblocking(false).expect("blocking");
    s.set_read_timeout(Some(Duration::from_secs(2))).expect("t");
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = s.read(&mut buf).unwrap_or(0);
        raw.extend_from_slice(&buf[..n]);
        let text = String::from_utf8_lossy(&raw).into_owned();
        let done = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
            let want = head
                .to_ascii_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: ").map(str::to_string))
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0);
            body.len() >= want
        });
        if n == 0 || done {
            break;
        }
    }
    seen.lock()
        .expect("seen")
        .push(String::from_utf8_lossy(&raw).into_owned());
    let until = Instant::now() + r.delay;
    while Instant::now() < until && !stop.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(10));
    }
    let _ = s.write_all(
        format!(
            "HTTP/1.1 {} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            r.status,
            r.body.len(),
            r.body
        )
        .as_bytes(),
    );
}

/// A home with a ready config over `ids` (all enabled) and the key file.
fn setup(ids: &[&str]) -> (tempfile::TempDir, Env) {
    let home = tempfile::tempdir().expect("home");
    let env = Env::default().with_os("HOME", home.path());
    let conns = ids
        .iter()
        .map(|id| Connection {
            id: id.to_string(),
            label: id.to_string(),
            enabled: true,
        })
        .collect();
    config::save(
        &env,
        &config::defaults("k.env", "OPENCODE_API_KEY", conns, false),
    )
    .expect("config");
    let dir = key_dir(&env);
    fs::create_dir_all(&dir).expect("key dir");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("dir mode");
    let file = dir.join("k.env");
    fs::write(&file, format!("OPENCODE_API_KEY={KEY}\n")).expect("key file");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("file mode");
    (home, env)
}

fn cache_file(env: &Env) -> std::path::PathBuf {
    config::helper_dir(env).join("session-check.json")
}

fn sentence(env: &Env, c: &Console, now: i64) -> Option<String> {
    session_check::sentence_with(env, &c.endpoints(), now, LIMIT)
}

const GOOD: &str = r#"{"id":"msg_1","type":"message","role":"assistant","content":[]}"#;
const NOT_REACHABLE_TAIL: &str = "): send helper jobs to Go with `--role bulk`, Sonnet last.";

fn err(kind: &str, message: &str) -> String {
    format!(r#"{{"type":"error","error":{{"type":"{kind}","message":"{message}"}}}}"#)
}

#[test]
fn a_reachable_console_says_so_and_asks_the_default_roles_model_with_one_token() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    assert_eq!(
        sentence(&env, &c, NOW).as_deref(),
        Some("Console Haiku is reachable (p1).")
    );
    let seen = c.requests();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].starts_with("POST /inference/anthropic/v1/messages HTTP/1.1"),
        "{}",
        seen[0]
    );
    assert!(
        seen[0].contains(r#""model":"p1/claude-haiku-5-5""#),
        "{}",
        seen[0]
    );
    assert!(seen[0].contains(r#""max_tokens":1"#), "{}", seen[0]);
}

#[test]
fn the_first_failing_connection_gives_way_to_the_second_and_the_check_stops_there() {
    let (_h, env) = setup(&["p1", "p2", "p3"]);
    let c = Console::new(vec![
        reply(401, &err("authentication_error", "Invalid credential")),
        reply(200, GOOD),
    ]);
    assert_eq!(
        sentence(&env, &c, NOW).as_deref(),
        Some("Console Haiku is reachable (p2).")
    );
    let seen = c.requests();
    assert_eq!(seen.len(), 2, "p3 is not asked once p2 answers");
    assert!(seen[0].contains(r#""model":"p1/"#), "{}", seen[0]);
    assert!(seen[1].contains(r#""model":"p2/"#), "{}", seen[1]);
}

#[test]
fn a_disabled_connection_is_not_asked() {
    let (_h, env) = setup(&["p1", "p2"]);
    let mut cfg = config::load(&env).expect("load").expect("config");
    cfg.connections[0].enabled = false;
    config::save(&env, &cfg).expect("save");
    let c = Console::new(vec![reply(200, GOOD)]);
    assert_eq!(
        sentence(&env, &c, NOW).as_deref(),
        Some("Console Haiku is reachable (p2).")
    );
    assert!(c.requests()[0].contains(r#""model":"p2/"#));
}

#[test]
fn when_every_connection_fails_each_gets_its_short_class() {
    let (_h, env) = setup(&["a", "b", "c", "d", "e"]);
    let c = Console::new(vec![
        reply(401, &err("authentication_error", "Invalid credential")),
        reply(403, &err("permission_error", "Model access is disabled.")),
        reply(
            400,
            &err(
                "invalid_request_error",
                "Your credit balance is too low to access the API.",
            ),
        ),
        reply(429, &err("rate_limit_error", "Slow down")),
        reply(500, "upstream broke"),
    ]);
    let want = format!(
        "Console Haiku is not reachable (a: auth; b: access; c: credit; d: quota; e: network{NOT_REACHABLE_TAIL}"
    );
    assert_eq!(sentence(&env, &c, NOW).as_deref(), Some(want.as_str()));
    assert_eq!(c.requests().len(), 5);
}

#[test]
fn a_call_that_does_not_answer_in_time_is_not_checked_and_the_session_is_not_held() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![Reply {
        status: 200,
        body: GOOD.to_string(),
        delay: Duration::from_secs(3),
    }]);
    let started = Instant::now();
    let got = session_check::sentence_with(&env, &c.endpoints(), NOW, Duration::from_millis(300));
    assert_eq!(
        got.as_deref(),
        Some("Console Haiku was not checked (timeout).")
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
}

#[test]
fn the_limit_covers_the_whole_check_not_each_call() {
    // Each call answers in 200 ms with a failure; three of them are more than the 300 ms limit.
    let (_h, env) = setup(&["a", "b", "c"]);
    let slow = |s| Reply {
        status: s,
        body: "x".to_string(),
        delay: Duration::from_millis(200),
    };
    let c = Console::new(vec![slow(500), slow(500), slow(500)]);
    let got = session_check::sentence_with(&env, &c.endpoints(), NOW, Duration::from_millis(300));
    assert_eq!(
        got.as_deref(),
        Some("Console Haiku was not checked (timeout).")
    );
}

#[test]
fn a_timeout_adds_no_mark_and_the_unfinished_result_is_cached_too() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![Reply {
        status: 500,
        body: "x".to_string(),
        delay: Duration::from_secs(3),
    }]);
    let first = session_check::sentence_with(&env, &c.endpoints(), NOW, Duration::from_millis(200));
    assert_eq!(
        first.as_deref(),
        Some("Console Haiku was not checked (timeout).")
    );
    assert!(status::failed(&env).is_empty());
    // A second session soon after does not try again.
    let again = sentence(&env, &c, NOW + 60);
    assert_eq!(again, first);
    assert_eq!(c.requests().len(), 1);
}

#[test]
fn a_session_inside_30_minutes_reuses_the_cache_and_makes_no_call() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    let first = sentence(&env, &c, NOW);
    assert_eq!(c.requests().len(), 1);
    let again = sentence(&env, &c, NOW + CACHE_SECS - 1);
    assert_eq!(again, first);
    assert_eq!(c.requests().len(), 1, "no second call");
}

#[test]
fn a_failure_is_cached_too() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(401, &err("authentication_error", "no"))]);
    let first = sentence(&env, &c, NOW).expect("a sentence");
    assert!(first.contains("(p1: auth"), "{first}");
    assert_eq!(sentence(&env, &c, NOW + 5).as_deref(), Some(first.as_str()));
    assert_eq!(c.requests().len(), 1);
}

#[test]
fn an_expired_cache_makes_a_call_and_the_new_answer_replaces_it() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![
        reply(401, &err("authentication_error", "no")),
        reply(200, GOOD),
    ]);
    assert!(
        sentence(&env, &c, NOW)
            .expect("first")
            .contains("not reachable")
    );
    let later = sentence(&env, &c, NOW + CACHE_SECS);
    assert_eq!(later.as_deref(), Some("Console Haiku is reachable (p1)."));
    assert_eq!(c.requests().len(), 2);
    // The new answer is the cache now.
    assert_eq!(sentence(&env, &c, NOW + CACHE_SECS + 1), later);
    assert_eq!(c.requests().len(), 2);
}

#[test]
fn a_cache_from_the_future_or_from_other_connections_is_not_trusted() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    sentence(&env, &c, NOW);
    // A clock that went back: the cache is older than "now" by a negative age.
    sentence(&env, &c, NOW - 10);
    assert_eq!(c.requests().len(), 2, "a cache newer than now is ignored");
    // The user changes the connections: the old answer says nothing about the new ones.
    let mut cfg = config::load(&env).expect("load").expect("config");
    cfg.connections[0].id = "p9".to_string();
    config::save(&env, &cfg).expect("save");
    assert_eq!(
        sentence(&env, &c, NOW - 10).as_deref(),
        Some("Console Haiku is reachable (p9).")
    );
    assert_eq!(c.requests().len(), 3);
}

#[test]
fn a_cache_file_that_is_not_usable_is_a_fresh_check() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    fs::create_dir_all(config::helper_dir(&env)).expect("dir");
    for junk in ["", "not json", "[]", r#"{"ts":"soon"}"#] {
        fs::write(cache_file(&env), junk).expect("junk");
        assert_eq!(
            sentence(&env, &c, NOW).as_deref(),
            Some("Console Haiku is reachable (p1).")
        );
    }
    assert_eq!(c.requests().len(), 4);
}

#[test]
fn a_success_clears_a_stale_failed_mark_on_that_connection_only() {
    let (_h, env) = setup(&["p1", "p2"]);
    status::mark_failed(&env, "p1", "auth", NOW - 100).expect("mark");
    status::mark_failed(&env, "p2", "quota", NOW - 100).expect("mark");
    let c = Console::new(vec![
        reply(401, &err("authentication_error", "no")),
        reply(200, GOOD),
    ]);
    sentence(&env, &c, NOW);
    let failed = status::failed(&env);
    assert!(
        failed.contains_key("p1"),
        "a failure here does not clear: {failed:?}"
    );
    assert!(!failed.contains_key("p2"), "p2 answered: {failed:?}");
}

#[test]
fn a_failure_adds_no_mark() {
    let (_h, env) = setup(&["p1", "p2"]);
    let c = Console::new(vec![
        reply(401, &err("authentication_error", "no")),
        reply(403, &err("permission_error", "no")),
    ]);
    assert!(sentence(&env, &c, NOW).is_some());
    assert!(status::failed(&env).is_empty());
}

#[test]
fn a_good_check_makes_no_state_file_when_there_is_nothing_to_clear() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    sentence(&env, &c, NOW);
    assert!(
        !config::helper_dir(&env)
            .join("connections-state.json")
            .exists()
    );
}

#[test]
fn the_cache_holds_the_time_statuses_and_classes_at_mode_600_and_never_the_key_or_a_body() {
    let (_h, env) = setup(&["p1", "p2"]);
    // Both servers' bodies echo the key; neither may reach the cache or the sentence.
    let c = Console::new(vec![
        reply(
            401,
            &err(
                "authentication_error",
                &format!("bad key {KEY} for x-api-key: {KEY}"),
            ),
        ),
        reply(500, &format!("rejected {KEY}")),
    ]);
    let said = sentence(&env, &c, NOW).expect("a sentence");
    let path = cache_file(&env);
    let text = fs::read_to_string(&path).expect("cache file");
    let mode = fs::metadata(&path).expect("meta").permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(text.contains(&NOW.to_string()), "{text}");
    assert!(text.contains("auth") && text.contains("network"), "{text}");
    for secret in [KEY, "bad key", "rejected", "Invalid", "x-api-key"] {
        assert!(!text.contains(secret), "{secret} in {text}");
        assert!(!said.contains(secret), "{secret} in {said}");
    }
}

#[test]
fn nothing_is_asked_without_an_enabled_connection_or_a_console_default_role() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    let mut cfg = config::load(&env).expect("load").expect("config");
    cfg.connections[0].enabled = false;
    config::save(&env, &cfg).expect("save");
    assert_eq!(sentence(&env, &c, NOW), None);
    cfg.connections[0].enabled = true;
    cfg.roles.remove(&Role::Default);
    config::save(&env, &cfg).expect("save");
    assert_eq!(sentence(&env, &c, NOW), None);
    assert!(c.requests().is_empty());
}

#[test]
fn a_key_that_cannot_be_read_gives_no_sentence_and_no_call() {
    let (_h, env) = setup(&["p1"]);
    fs::remove_file(key_dir(&env).join("k.env")).expect("rm");
    let c = Console::new(vec![reply(200, GOOD)]);
    assert_eq!(sentence(&env, &c, NOW), None);
    assert!(c.requests().is_empty());
}

#[cfg(debug_assertions)]
#[test]
fn the_production_entry_honors_the_proxy_and_the_test_console() {
    let (_h, env) = setup(&["p1"]);
    let c = Console::new(vec![reply(200, GOOD)]);
    let base = c.endpoints().console;
    let env = env.with("ANTHOLOGY_HELPER_TEST_CONSOLE", &base);
    assert_eq!(
        session_check::sentence(&env, NOW).as_deref(),
        Some("Console Haiku is reachable (p1).")
    );
    assert_eq!(c.requests().len(), 1);
    // The same call through a proxy that is not there goes to the proxy, not to the Console.
    let dead = {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind");
        l.local_addr().expect("addr").port()
    };
    let env = env.with("HTTPS_PROXY", &format!("http://127.0.0.1:{dead}"));
    let again = session_check::sentence(&env, NOW + CACHE_SECS + 1).expect("a sentence");
    assert!(again.contains("(p1: network"), "{again}");
    assert_eq!(c.requests().len(), 1, "the proxy was used");
}
