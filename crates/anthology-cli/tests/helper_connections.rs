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
use anthology_testkit::http::{Route, TestServer};

const BIN: &str = env!("CARGO_BIN_EXE_anthology");
const KEY: &str = "test-key-not-real-0123456789";
const MESSAGES: &str = "/inference/anthropic/v1/messages";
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

    fn run(&self, args: &[&str], console: Option<&str>) -> (i32, Value) {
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
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&out.stderr);
        let doc = json::loads(&stdout)
            .unwrap_or_else(|_| panic!("stdout is not JSON: {stdout:?} (stderr: {stderr})"));
        (out.status.code().expect("exit code"), doc)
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
        str_of(&doc, "error").contains("nothing to run on"),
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

fn failed_of<'a>(doc: &'a Value, id: &str) -> &'a Value {
    let c = listed(doc)
        .iter()
        .find(|c| str_of(c, "id") == id)
        .unwrap_or_else(|| panic!("{id} not listed"));
    field(c, "failed")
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
    let reason = str_of(&results[0], "reason");
    assert!(reason.starts_with("auth"), "{reason}");
    assert!(!reason.contains(KEY));

    let (_, doc) = sb.run(&["list"], None);
    for id in ["a", "b"] {
        let failed = failed_of(&doc, id);
        assert_eq!(str_of(failed, "reason"), reason, "{id}");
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
    let server = TestServer::http();
    // Each reply takes about 1.5 s (5 bytes, 300 ms before each); one after another the four
    // would take 6 s.
    server.route(
        MESSAGES,
        Route::ok(b"{\"a\":").slow(1, std::time::Duration::from_millis(300)),
    );
    let started = std::time::Instant::now();
    let (code, doc) = sb.run(&["check"], Some(&server.url("/inference/anthropic")));
    let took = started.elapsed();
    assert_eq!(code, 0, "{doc:?}");
    assert!(
        took.as_secs_f64() < 4.0,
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
fn discover_reports_that_the_console_lists_no_connections_and_changes_nothing() {
    let sb = Sandbox::new(vec![conn("a", true)]);
    for args in [&["discover"][..], &["discover", "--add"]] {
        let (code, doc) = sb.run(args, None);
        assert_eq!(code, 1, "{args:?}: {doc:?}");
        assert!(!bool_of(&doc, "ok"));
        assert_eq!(str_of(&doc, "error"), NO_LISTING);
    }
    assert_eq!(sb.ids(), [("a".into(), true)]);
}
