//! `helper setup preview|apply`. No call leaves the machine: `detect` is a closure, and
//! `--check` talks to the testkit's local server. The key value in every test is a canary built at
//! run time; no assertion prints it.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anthology_core::Env;
use anthology_helper::config::{self, Role};
use anthology_helper::keyfile::key_dir;
use anthology_helper::pairing::Endpoint;
use anthology_helper::plugin_option::{self, OPTION_ENV};
use anthology_helper::setup::{self, Repo, SetupArgs, apply, preview};
use anthology_helper::terms;
use anthology_pycompat::json::{self, Value};
use anthology_testkit::http::{Route, TestServer};

const VAR: &str = "OPENCODE_API_KEY";

fn canary() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{}-{}-{}", "canary", std::process::id(), nanos)
}

struct Fixture {
    _home: tempfile::TempDir,
    _repo: tempfile::TempDir,
    env: Env,
    home: PathBuf,
    repo: PathBuf,
    key: String,
}

/// A home with no key folder and an empty repo folder.
fn bare() -> Fixture {
    let home = tempfile::tempdir().unwrap();
    let repo = tempfile::tempdir().unwrap();
    Fixture {
        env: Env::default().with_os("HOME", home.path()),
        home: home.path().to_path_buf(),
        repo: repo.path().to_path_buf(),
        _home: home,
        _repo: repo,
        key: canary(),
    }
}

/// `bare` plus `k.env` (mode 600) in a key folder (mode 700).
fn with_key_file() -> Fixture {
    let f = bare();
    let dir = key_dir(&f.env);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    put_key(&f, 0o600);
    f
}

fn put_key(f: &Fixture, mode: u32) {
    let path = key_dir(&f.env).join("k.env");
    fs::write(&path, format!("{VAR}={}\n", f.key)).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
}

fn args(f: &Fixture) -> SetupArgs {
    SetupArgs {
        cwd: f.repo.clone(),
        key_file: Some("k.env".to_string()),
        key_var: Some(VAR.to_string()),
        connections: vec![("acct-1".to_string(), "Main".to_string())],
        ..SetupArgs::default()
    }
}

fn repo(f: &Fixture, approved: bool) -> Repo {
    Repo {
        root: f.repo.clone(),
        approved,
        helper: false,
    }
}

fn no_go() -> bool {
    false
}

fn text(v: &Value) -> String {
    json::dumps(v, &json::COMPACT_SORTED)
}

fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.as_object()
        .and_then(|o| o.get(key))
        .unwrap_or_else(|| panic!("no key {key}"))
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    get(v, key)
        .as_array()
        .unwrap_or_else(|| panic!("{key} is not an array"))
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    list(v, key)
        .iter()
        .map(|s| s.as_str().expect("string").to_string())
        .collect()
}

fn never_written(_: &Path) -> Result<bool, String> {
    panic!("the repo switch must not be written");
}

#[test]
fn nothing_to_offer_says_nothing_and_writes_nothing() {
    let f = bare();
    let out = preview(&f.env, &args(&f), &repo(&f, true), &no_go);
    assert_eq!(get(&out, "offer").as_bool(), Some(false));
    assert!(list(&out, "key_files").is_empty());
    assert_eq!(get(&out, "go_seen").as_bool(), Some(false));
    assert!(list(&out, "says").is_empty());
    assert!(!config::helper_dir(&f.env).exists(), "preview wrote a file");
    assert!(!key_dir(&f.env).exists());
}

#[test]
fn go_seen_alone_is_an_offer() {
    let f = bare();
    let out = preview(&f.env, &args(&f), &repo(&f, false), &|| true);
    assert_eq!(get(&out, "offer").as_bool(), Some(true));
    assert_eq!(get(&out, "go_seen").as_bool(), Some(true));
    assert!(list(&out, "key_files").is_empty());
}

#[test]
fn a_found_key_file_is_offered_without_its_value() {
    let f = with_key_file();
    let mut a = args(&f);
    a.check = false;
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    assert_eq!(get(&out, "offer").as_bool(), Some(true));
    let files = list(&out, "key_files");
    assert_eq!(files.len(), 1);
    assert_eq!(get(&files[0], "file").as_str(), Some("k.env"));
    assert_eq!(get(&files[0], "var").as_str(), Some(VAR));
    assert_eq!(get(&files[0], "mode_ok").as_bool(), Some(true));
    assert_eq!(get(&files[0], "dir_mode_ok").as_bool(), Some(true));
    assert!(!text(&out).contains(&f.key), "the key value is in the JSON");
    assert!(
        strings(&out, "errors").is_empty(),
        "{:?}",
        strings(&out, "errors")
    );
    // Nothing is written by a preview.
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn a_key_file_with_a_loose_mode_is_flagged_in_the_listing() {
    let f = with_key_file();
    put_key(&f, 0o644);
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    let files = list(&out, "key_files");
    assert_eq!(get(&files[0], "mode_ok").as_bool(), Some(false));
    assert_eq!(get(&files[0], "dir_mode_ok").as_bool(), Some(true));
    assert!(!text(&out).contains(&f.key));
}

#[test]
fn says_holds_the_nine_statements_word_for_word() {
    let f = with_key_file();
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    assert_eq!(
        strings(&out, "says"),
        [
            "Files in a job's scope go to OpenCode and then to the model's provider (Anthropic for the console roles, under your own key and its terms).",
            "The helper sets no budget of its own: only the provider's limits stop a run. Spend per connection is reported from Claude Code's list-price estimate and can differ from your invoice.",
            "Keep Extra Usage off on Go.",
            "Haiku-tier work now runs on your key, not in an in-session Haiku subagent.",
            "The defaults were picked for Europe and US regions.",
            "The worker is Claude Code, so it can reach the MCP servers a job lists, and each job lists only what it needs.",
            "Anthropic does not support routing Claude Code to non-Claude models through a gateway; the go roles do that, and you decide.",
            "Once the helper is on for a repo, each session start there sends your key and one tiny test call to OpenCode to check that the default role's model can be reached on Console: one call per enabled connection until one answers, at most once every 30 minutes, with up to 4 seconds of waiting when it asks.",
            "See the disclaimer in docs/helper.md.",
        ]
    );
    let disclaimer = get(&out, "disclaimer").as_str().expect("disclaimer");
    assert!(disclaimer.contains("Anthology's authors take no responsibility for them."));
    assert!(disclaimer.contains("your own"), "{disclaimer}");
}

#[test]
fn the_preview_shows_the_config_diff_and_the_roles_with_their_notes() {
    let f = with_key_file();
    let mut a = args(&f);
    a.go = true;
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let diff = get(get(&out, "diffs"), "config")
        .as_str()
        .expect("config diff");
    assert!(
        diff.starts_with("--- /dev/null\n+++ b/config.json\n"),
        "{diff}"
    );
    assert!(diff.contains("+  \"key_file\": \"k.env\","), "{diff}");
    assert!(get(get(&out, "diffs"), "repo").as_object().is_none());
    let roles = list(&out, "roles");
    let row = |name: &str| {
        roles
            .iter()
            .find(|r| get(r, "role").as_str() == Some(name))
            .unwrap_or_else(|| panic!("no role {name}"))
    };
    assert_eq!(get(row("default"), "endpoint").as_str(), Some("console"));
    assert_eq!(
        get(row("default"), "model").as_str(),
        Some("claude-haiku-5-5")
    );
    assert_eq!(
        get(row("default"), "note").as_str(),
        Some("Requests are retained for 30 days")
    );
    assert_eq!(get(row("bulk"), "model").as_str(), Some("glm-5.3-flash"));
    assert!(get(row("fallback"), "note").as_str().is_none());
    let conns = list(&out, "connections");
    assert_eq!(get(&conns[0], "id").as_str(), Some("acct-1"));
    assert_eq!(get(&conns[0], "label").as_str(), Some("Main"));
    assert!(
        get(&conns[0], "check").as_str().is_none(),
        "no --check, no check"
    );
}

#[test]
fn an_approved_repo_gets_a_switch_diff() {
    let f = with_key_file();
    let out = preview(&f.env, &args(&f), &repo(&f, true), &no_go);
    let diff = get(get(&out, "diffs"), "repo").as_str().expect("repo diff");
    assert!(diff.contains("+  \"helper\": true"), "{diff}");
    let facts = get(&out, "repo");
    assert_eq!(get(facts, "approved").as_bool(), Some(true));
    assert_eq!(get(facts, "helper").as_bool(), Some(false));
}

#[test]
fn a_go_claude_role_typed_by_the_user_is_an_error() {
    let f = with_key_file();
    let mut a = args(&f);
    a.roles = vec![(Role::Bulk, Endpoint::Go, "claude-haiku-5-5".to_string())];
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let errors = strings(&out, "errors");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("never runs a Claude model")),
        "{errors:?}"
    );
    let refused = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&refused, "ok").as_bool(), Some(false));
    assert!(!strings(&refused, "errors").is_empty());
    assert!(
        !config::config_path(&f.env).exists(),
        "a refused apply wrote"
    );
}

/// Go and no connection: the arguments of a user who has only OpenCode Go.
fn go_only(f: &Fixture) -> SetupArgs {
    SetupArgs {
        connections: Vec::new(),
        go: true,
        roles: vec![(Role::Default, Endpoint::Go, "glm-5.3-flash".to_string())],
        ..args(f)
    }
}

#[test]
fn a_go_only_setup_with_a_go_default_role_previews_and_applies_with_no_console_role() {
    let f = with_key_file();
    let a = go_only(&f);
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    assert!(strings(&out, "errors").is_empty(), "{}", text(&out));
    let roles = list(&out, "roles");
    assert!(!roles.is_empty());
    assert!(
        roles
            .iter()
            .all(|r| get(r, "endpoint").as_str() == Some("go")),
        "{}",
        text(&out)
    );
    let applied = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(
        get(&applied, "ok").as_bool(),
        Some(true),
        "{}",
        text(&applied)
    );
    let saved = config::load(&f.env).unwrap().expect("config saved");
    assert!(saved.connections.is_empty());
    assert!(
        saved.roles.values().all(|r| r.endpoint == Endpoint::Go),
        "{:?}",
        saved.roles
    );
    assert_eq!(saved.roles[&Role::Default].model, "glm-5.3-flash");
    assert_eq!(saved.roles[&Role::Bulk].model, "glm-5.3-flash");
    assert!(!saved.roles.contains_key(&Role::Fallback));
}

#[test]
fn a_go_only_setup_without_a_default_role_says_to_pass_one() {
    let f = with_key_file();
    let mut a = go_only(&f);
    a.roles = Vec::new();
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let errors = strings(&out, "errors");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("--role default=go:<model>")),
        "{errors:?}"
    );
    let refused = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&refused, "ok").as_bool(), Some(false));
    assert!(
        strings(&refused, "errors")
            .iter()
            .any(|e| e.contains("--role default=go:<model>"))
    );
    assert!(
        !config::config_path(&f.env).exists(),
        "a refused apply wrote"
    );
}

#[test]
fn a_go_only_setup_still_refuses_a_claude_model_on_go() {
    let f = with_key_file();
    let mut a = go_only(&f);
    a.roles = vec![(Role::Default, Endpoint::Go, "claude-haiku-5-5".to_string())];
    let refused = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&refused, "ok").as_bool(), Some(false));
    assert!(
        strings(&refused, "errors")
            .iter()
            .any(|e| e.contains("never runs a Claude model")),
        "{}",
        text(&refused)
    );
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn go_with_a_connection_keeps_the_console_roles() {
    let f = with_key_file();
    let mut a = args(&f);
    a.go = true;
    let applied = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(
        get(&applied, "ok").as_bool(),
        Some(true),
        "{}",
        text(&applied)
    );
    let saved = config::load(&f.env).unwrap().unwrap();
    assert_eq!(saved.roles[&Role::Default].endpoint, Endpoint::Console);
    assert_eq!(saved.roles[&Role::Fallback].endpoint, Endpoint::Console);
    assert_eq!(saved.roles[&Role::Bulk].endpoint, Endpoint::Go);
}

#[test]
fn apply_deletes_the_session_start_cache() {
    let f = with_key_file();
    let cache = config::helper_dir(&f.env).join("session-check.json");
    fs::create_dir_all(cache.parent().unwrap()).unwrap();
    fs::write(&cache, "{}").unwrap();
    let out = apply(&f.env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    assert!(!cache.exists(), "the next session start asks again");
}

#[test]
fn apply_writes_only_the_config_and_the_repo_switch() {
    let f = with_key_file();
    let user_files = [
        (
            f.home.join(".claude").join("settings.json"),
            "{\"model\":\"x\"}\n",
        ),
        (f.home.join(".claude.json"), "{\"projects\":{}}\n"),
    ];
    for (path, body) in &user_files {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let before: Vec<Vec<u8>> = user_files
        .iter()
        .map(|(p, _)| fs::read(p).unwrap())
        .collect();
    let key_before = fs::read(key_dir(&f.env).join("k.env")).unwrap();

    let mut a = args(&f);
    a.repo_on = true;
    let asked = Cell::new(PathBuf::new());
    let write = |root: &Path| -> Result<bool, String> {
        asked.set(root.to_path_buf());
        Ok(true)
    };
    let out = apply(&f.env, &a, &repo(&f, true), &write);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    assert!(!text(&out).contains(&f.key));
    assert_eq!(
        asked.take(),
        f.repo,
        "the switch was asked for the repo root"
    );

    let saved = config::load(&f.env).unwrap().expect("config saved");
    assert_eq!(saved.key_file, "k.env");
    assert_eq!(saved.key_var, VAR);
    assert_eq!(saved.connections.len(), 1);
    assert_eq!(saved.connections[0].id, "acct-1");
    let mode = fs::metadata(config::config_path(&f.env))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    let config_text = fs::read_to_string(config::config_path(&f.env)).unwrap();
    assert!(!config_text.contains(&f.key));

    let after: Vec<Vec<u8>> = user_files
        .iter()
        .map(|(p, _)| fs::read(p).unwrap())
        .collect();
    assert_eq!(before, after, "the user's own Claude Code files changed");
    assert_eq!(key_before, fs::read(key_dir(&f.env).join("k.env")).unwrap());
    // The fake switch writes nothing, so the repo folder itself must still be empty.
    assert!(
        fs::read_dir(&f.repo).unwrap().next().is_none(),
        "apply wrote into the repo itself"
    );
}

#[test]
fn an_unapproved_repo_gets_no_switch() {
    let f = with_key_file();
    let mut a = args(&f);
    a.repo_on = true;
    let out = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    assert!(config::config_path(&f.env).exists());
    assert_eq!(get(&out, "repo_switch").as_str(), Some("repo not approved"));
}

#[test]
fn the_switch_is_left_alone_unless_asked_for() {
    let f = with_key_file();
    let out = apply(&f.env, &args(&f), &repo(&f, true), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true));
    assert_eq!(get(&out, "repo_switch").as_str(), Some("not requested"));
}

#[test]
fn a_terms_note_changes_nothing_about_acceptance() {
    assert!(terms::note("glm-5.3-flash").is_some());
    assert!(terms::note("glm-9-unlisted").is_none());
    let with_note = |model: &str| {
        let f = with_key_file();
        let mut a = args(&f);
        a.roles = vec![(Role::Bulk, Endpoint::Go, model.to_string())];
        let out = preview(&f.env, &a, &repo(&f, false), &no_go);
        let applied = apply(&f.env, &a, &repo(&f, false), &never_written);
        let saved = config::load(&f.env).unwrap();
        (
            strings(&out, "errors"),
            get(&applied, "ok").as_bool(),
            saved.is_some(),
        )
    };
    assert_eq!(with_note("glm-5.3-flash"), with_note("glm-9-unlisted"));
    assert_eq!(with_note("glm-5.3-flash"), (Vec::new(), Some(true), true));
}

#[test]
fn a_bad_key_mode_blocks_apply() {
    let f = with_key_file();
    put_key(&f, 0o644);
    let out = apply(&f.env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(false));
    let errors = strings(&out, "errors");
    assert!(errors.iter().any(|e| e.contains("600")), "{errors:?}");
    assert!(!text(&out).contains(&f.key));
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn a_loose_key_folder_blocks_apply() {
    let f = with_key_file();
    fs::set_permissions(key_dir(&f.env), fs::Permissions::from_mode(0o755)).unwrap();
    let out = apply(&f.env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(false));
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn an_existing_config_keeps_its_limits() {
    let f = with_key_file();
    let mut cfg = config::defaults("k.env", VAR, Vec::new(), false);
    cfg.stall_secs = 77;
    config::save(&f.env, &cfg).unwrap();
    let out = apply(&f.env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let saved = config::load(&f.env).unwrap().unwrap();
    assert_eq!(saved.stall_secs, 77);
    assert_eq!(saved.connections.len(), 1);
}

/// `--check` asks the local test server, once per enabled connection, with the key the file holds.
#[test]
fn check_reports_each_connection_and_never_the_key() {
    let f = with_key_file();
    let server = TestServer::http();
    server.route(
        "/inference/anthropic/v1/messages",
        Route::ok(br#"{"id":"m","type":"message","role":"assistant","content":[]}"#),
    );
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let mut a = args(&f);
    a.check = true;
    let out = preview(&env, &a, &repo(&f, false), &no_go);
    let conns = list(&out, "connections");
    assert_eq!(conns.len(), 1);
    assert_eq!(
        get(get(&conns[0], "check"), "ok").as_bool(),
        Some(true),
        "{}",
        text(&out)
    );
    assert_eq!(server.requests().len(), 1);
    assert!(!text(&out).contains(&f.key));
}

/// `apply --check` saves first, then asks the same question as `preview --check`.
#[test]
fn apply_check_saves_the_config_then_reports_each_connection_and_never_the_key() {
    let f = with_key_file();
    let server = TestServer::http();
    server.route(
        "/inference/anthropic/v1/messages",
        Route::ok(br#"{"id":"m","type":"message","role":"assistant","content":[]}"#),
    );
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let mut a = args(&f);
    a.check = true;
    let out = apply(&env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let conns = list(&out, "connections");
    assert_eq!(conns.len(), 1);
    assert_eq!(get(&conns[0], "id").as_str(), Some("acct-1"));
    assert_eq!(
        get(get(&conns[0], "check"), "ok").as_bool(),
        Some(true),
        "{}",
        text(&out)
    );
    assert_eq!(server.requests().len(), 1);
    assert!(!text(&out).contains(&f.key));
    assert!(config::config_path(&f.env).exists());
}

/// The config lock is let go after the save and before the first check call, so a session start
/// that wants it is not held up by a check that can take 30 seconds.
#[test]
fn apply_releases_the_config_lock_after_the_save_and_before_the_checks() {
    let f = with_key_file();
    let server = TestServer::http();
    server.route(
        "/inference/anthropic/v1/messages",
        Route::ok(br#"{"id":"m","type":"message","role":"assistant","content":[]}"#),
    );
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let mut a = args(&f);
    a.check = true;
    let released = Cell::new(0);
    let release = || {
        released.set(released.get() + 1);
        assert!(
            config::config_path(&env).exists(),
            "released before the save"
        );
        assert!(server.requests().is_empty(), "released after a check call");
    };
    let out = setup::apply_with(&env, &a, &repo(&f, false), &never_written, &release);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    assert_eq!(released.get(), 1);
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn apply_without_check_makes_no_call_and_reports_no_checks() {
    let f = with_key_file();
    let server = TestServer::http();
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let out = apply(&env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    assert!(server.requests().is_empty());
    assert!(!out.as_object().unwrap().contains_key("connections"));
}

#[test]
fn a_refused_apply_makes_no_check_call() {
    let f = with_key_file();
    put_key(&f, 0o644);
    let server = TestServer::http();
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let mut a = args(&f);
    a.check = true;
    let out = apply(&env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(false));
    assert!(server.requests().is_empty());
}

#[test]
fn a_failed_check_names_the_reason_not_the_key() {
    let f = with_key_file();
    let server = TestServer::http();
    server.route(
        "/inference/anthropic/v1/messages",
        Route::with_status(401, br#"{"error":{"message":"Invalid credential"}}"#),
    );
    let env = f.env.clone().with(
        "ANTHOLOGY_HELPER_TEST_CONSOLE",
        &server.url("/inference/anthropic"),
    );
    let mut a = args(&f);
    a.check = true;
    let out = preview(&env, &a, &repo(&f, false), &no_go);
    let check = get(&list(&out, "connections")[0], "check");
    assert_eq!(get(check, "ok").as_bool(), Some(false));
    assert_eq!(get(check, "reason").as_str(), Some("auth"));
    let detail = get(check, "detail").as_str().expect("detail");
    assert!(
        detail.contains("401") && detail.contains("Invalid credential"),
        "{detail}"
    );
    assert!(!text(&out).contains(&f.key));
}

#[test]
fn a_check_with_no_usable_key_says_unchecked() {
    let f = with_key_file();
    put_key(&f, 0o644);
    let mut a = args(&f);
    a.check = true;
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let check = get(&list(&out, "connections")[0], "check");
    assert_eq!(get(check, "ok").as_bool(), Some(false));
    assert_eq!(get(check, "reason").as_str(), Some("unchecked"));
    assert!(get(check, "detail").as_str().unwrap().contains("600"));
}

/// A key file left in the old folder, `~/.config/anthology/`.
fn put_stray(f: &Fixture, name: &str, body: &str) {
    let dir = f.home.join(".config").join("anthology");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    fs::write(&path, body).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn a_stray_key_file_is_listed_by_name_and_counts_toward_the_offer() {
    let f = bare();
    put_stray(&f, "old.env", &format!("{VAR}={}\n", f.key));
    put_stray(&f, "other.env", "SOMETHING_ELSE=1\n");
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    assert_eq!(get(&out, "offer").as_bool(), Some(true));
    assert_eq!(strings(&out, "stray_key_files"), ["old.env"]);
    assert!(list(&out, "key_files").is_empty());
    assert!(
        !text(&out).contains(&f.key),
        "the stray key value is in the JSON"
    );
    // Nothing in the preview moves or reads the file's value into errors.
    assert!(
        fs::read_to_string(f.home.join(".config/anthology/old.env"))
            .unwrap()
            .contains(&f.key)
    );
}

#[test]
fn no_stray_key_files_is_an_empty_list() {
    let f = with_key_file();
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    assert!(list(&out, "stray_key_files").is_empty());
}

#[test]
fn terms_rows_match_on_the_model_name_only() {
    assert_eq!(
        terms::note("claude-haiku-5-5"),
        Some("Requests are retained for 30 days")
    );
    assert_eq!(
        terms::note("acct-1/claude-haiku-5-5"),
        terms::note("claude-haiku-5-5")
    );
    for model in ["glm-5.3-flash", "glm-5.4", "kimi-k3.1-pro", "hy4"] {
        assert_eq!(
            terms::note(model),
            Some("Data retention: 0 days"),
            "{model}"
        );
    }
    assert!(terms::note("claude-sonnet-5-5").is_none());
    assert!(terms::note("hy4-flash").is_none());
    for model in [
        "glm-5.3-flash",
        "glm-5.4",
        "kimi-k3.1-pro",
        "hy4",
        "claude-haiku-5-5",
    ] {
        assert!(terms::note(model).unwrap().chars().count() <= 60, "{model}");
    }
}

fn write_repo_file(f: &Fixture, body: &str) {
    fs::create_dir_all(f.repo.join(".claude")).unwrap();
    fs::write(f.repo.join(".claude/anthology.json"), body).unwrap();
}

#[test]
fn a_malformed_repo_file_blocks_apply_before_the_config_is_saved() {
    let f = with_key_file();
    write_repo_file(&f, "this is not json");
    let mut a = args(&f);
    a.repo_on = true;
    let out = apply(&f.env, &a, &repo(&f, true), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(false), "{}", text(&out));
    let errors = strings(&out, "errors");
    assert!(
        errors
            .iter()
            .any(|e| e.contains("not a JSON object") && e.contains("nothing written")),
        "{errors:?}"
    );
    assert!(
        !config::config_path(&f.env).exists(),
        "the config was saved anyway"
    );
    // The preview names the same problem, with or without --repo-on.
    for repo_on in [true, false] {
        a.repo_on = repo_on;
        let shown = preview(&f.env, &a, &repo(&f, true), &no_go);
        let errors = strings(&shown, "errors");
        assert!(
            errors.iter().any(|e| e.contains("not a JSON object")),
            "{repo_on}: {errors:?}"
        );
        assert_eq!(
            errors
                .iter()
                .filter(|e| e.contains("not a JSON object"))
                .count(),
            1
        );
    }
}

#[test]
fn a_repo_file_that_is_a_link_or_has_two_links_blocks_apply() {
    use std::os::unix::fs::symlink;
    let f = with_key_file();
    let mut a = args(&f);
    a.repo_on = true;
    // The file is a link.
    fs::create_dir_all(f.repo.join(".claude")).unwrap();
    let target = f.home.join("elsewhere.json");
    fs::write(&target, "{}").unwrap();
    symlink(&target, f.repo.join(".claude/anthology.json")).unwrap();
    let out = apply(&f.env, &a, &repo(&f, true), &never_written);
    assert!(
        strings(&out, "errors")
            .iter()
            .any(|e| e.contains("it is a link")),
        "{}",
        text(&out)
    );
    // The file has a second hard link.
    fs::remove_file(f.repo.join(".claude/anthology.json")).unwrap();
    write_repo_file(&f, "{}");
    fs::hard_link(
        f.repo.join(".claude/anthology.json"),
        f.home.join("twin.json"),
    )
    .unwrap();
    let out = apply(&f.env, &a, &repo(&f, true), &never_written);
    assert!(
        strings(&out, "errors")
            .iter()
            .any(|e| e.contains("more than one hard link")),
        "{}",
        text(&out)
    );
    // The .claude folder is a link.
    fs::remove_file(f.home.join("twin.json")).unwrap();
    fs::remove_dir_all(f.repo.join(".claude")).unwrap();
    let real = f.home.join("real-claude");
    fs::create_dir_all(&real).unwrap();
    symlink(&real, f.repo.join(".claude")).unwrap();
    let out = apply(&f.env, &a, &repo(&f, true), &never_written);
    assert!(
        strings(&out, "errors")
            .iter()
            .any(|e| e.contains("the .claude folder is a link")),
        "{}",
        text(&out)
    );
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn a_bad_repo_file_does_not_matter_when_the_switch_is_not_asked_for() {
    let f = with_key_file();
    write_repo_file(&f, "this is not json");
    let out = apply(&f.env, &args(&f), &repo(&f, true), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
}

#[test]
fn the_repo_diff_is_empty_when_the_switch_is_already_on() {
    let f = with_key_file();
    write_repo_file(&f, "{\n  \"helper\": true\n}\n");
    let mut on = repo(&f, true);
    on.helper = true;
    let out = preview(&f.env, &args(&f), &on, &no_go);
    assert_eq!(get(get(&out, "diffs"), "repo").as_str(), Some(""));
}

#[test]
fn the_config_diff_is_against_the_file_as_it_is_on_disk() {
    let f = with_key_file();
    let cfg = config::defaults("k.env", VAR, Vec::new(), false);
    config::save(&f.env, &cfg).unwrap();
    // Same config, written with four-space indentation.
    let old = config::to_json(&cfg).replace("  ", "    ");
    fs::write(config::config_path(&f.env), &old).unwrap();
    let mut a = args(&f);
    a.connections = Vec::new();
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let diff = get(get(&out, "diffs"), "config")
        .as_str()
        .expect("config diff");
    assert!(
        diff.starts_with("--- a/config.json\n+++ b/config.json\n"),
        "{diff}"
    );
    assert!(diff.contains("-    \"key_file\": \"k.env\","), "{diff}");
    assert!(diff.contains("+  \"key_file\": \"k.env\","), "{diff}");
}

#[test]
fn a_one_line_change_is_one_removed_and_one_added_line_and_a_huge_file_is_not_diffed() {
    let f = with_key_file();
    let cfg = config::defaults("k.env", VAR, Vec::new(), false);
    config::save(&f.env, &cfg).unwrap();
    let mut a = args(&f);
    a.connections = Vec::new();
    a.quota = Some(config::QuotaBehavior::SonnetNow);
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    let diff = get(get(&out, "diffs"), "config").as_str().expect("diff");
    let body: Vec<&str> = diff.lines().skip(3).collect();
    let removed = body.iter().filter(|l| l.starts_with('-')).count();
    let added = body.iter().filter(|l| l.starts_with('+')).count();
    assert_eq!((removed, added), (1, 1), "{diff}");
    assert!(diff.contains("-  \"quota\": \"wait\","), "{diff}");
    assert!(diff.contains("+  \"quota\": \"sonnet\","), "{diff}");
    assert!(
        body.iter().filter(|l| l.starts_with(' ')).count() > 10,
        "{diff}"
    );
    // A saved file of 6,000 different lines is refused, not diffed.
    let mut big = String::new();
    for i in 0..6000 {
        big.push_str(&format!("line {i}\n"));
    }
    fs::write(config::config_path(&f.env), &big).unwrap();
    let out = preview(&f.env, &a, &repo(&f, false), &no_go);
    // The file no longer parses, so the plan reports it; the diff is the refusal text.
    assert_eq!(
        get(get(&out, "diffs"), "config").as_str(),
        Some("file too large to diff")
    );
    assert!(!strings(&out, "errors").is_empty());
}

#[test]
fn go_adds_bulk_to_an_existing_config_but_keeps_one_the_user_set() {
    let f = with_key_file();
    let cfg = config::defaults("k.env", VAR, Vec::new(), false);
    config::save(&f.env, &cfg).unwrap();
    let mut a = args(&f);
    a.go = true;
    let out = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let saved = config::load(&f.env).unwrap().unwrap();
    assert_eq!(saved.roles[&Role::Bulk].model, "glm-5.3-flash");
    // A bulk role the user chose stays when --go is passed again.
    a.roles = vec![(Role::Bulk, Endpoint::Go, "glm-5.4".to_string())];
    assert_eq!(
        get(&apply(&f.env, &a, &repo(&f, false), &never_written), "ok").as_bool(),
        Some(true)
    );
    a.roles = Vec::new();
    assert_eq!(
        get(&apply(&f.env, &a, &repo(&f, false), &never_written), "ok").as_bool(),
        Some(true)
    );
    let saved = config::load(&f.env).unwrap().unwrap();
    assert_eq!(saved.roles[&Role::Bulk].model, "glm-5.4");
    assert_eq!(saved.roles[&Role::Default].model, "claude-haiku-5-5");
    // The first run kept the saved limits as well.
    assert_eq!(saved.stall_secs, config::DEFAULT_STALL_SECS);
}

#[test]
fn apply_adds_nothing_under_home_but_the_helper_folder_and_the_repo_file() {
    use std::collections::BTreeSet;
    fn walk(dir: &Path, into: &mut BTreeSet<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            into.insert(path.clone());
            if path.is_dir() {
                walk(&path, into);
            }
        }
    }
    let f = with_key_file();
    let mut before = BTreeSet::new();
    walk(&f.home, &mut before);
    let mut a = args(&f);
    a.repo_on = true;
    let root = f.repo.clone();
    let write = move |_: &Path| -> Result<bool, String> {
        fs::create_dir_all(root.join(".claude")).unwrap();
        fs::write(root.join(".claude/anthology.json"), "{\"helper\": true}\n").unwrap();
        Ok(true)
    };
    let out = apply(&f.env, &a, &repo(&f, true), &write);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let mut after = BTreeSet::new();
    walk(&f.home, &mut after);
    // The lock file is the CLI's: the library adds the config and the folders on the way to it.
    let config_path = config::config_path(&f.env);
    let new: Vec<&PathBuf> = after.difference(&before).collect();
    for path in &new {
        assert!(config_path.starts_with(path), "{} appeared", path.display());
    }
    assert!(new.contains(&&config_path), "{new:?}");
    // Nothing that was there before went away.
    assert!(before.is_subset(&after));
    assert!(f.repo.join(".claude/anthology.json").exists());
}

/// The ids the session-start sync keeps for setup: the option set, no config saved yet.
fn with_plugin_ids(f: &Fixture, ids: &str) {
    plugin_option::sync(&f.env.clone().with(OPTION_ENV, ids)).unwrap();
}

fn no_connections(f: &Fixture) -> SetupArgs {
    SetupArgs {
        connections: Vec::new(),
        ..args(f)
    }
}

fn source(v: &Value) -> (String, Vec<String>) {
    let s = get(v, "connections_source");
    let kind = get(s, "kind").as_str().expect("kind").to_string();
    let ids = s
        .as_object()
        .and_then(|o| o.get("ids"))
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|i| i.as_str().unwrap().to_string()).collect())
        .unwrap_or_default();
    (kind, ids)
}

#[test]
fn the_preview_names_the_plugin_option_ids_and_where_they_came_from() {
    let f = with_key_file();
    with_plugin_ids(&f, "opt-a, opt-b");
    let out = preview(&f.env, &no_connections(&f), &repo(&f, false), &no_go);
    assert_eq!(
        source(&out),
        (
            "plugin_option".to_string(),
            vec!["opt-a".to_string(), "opt-b".to_string()]
        )
    );
    assert_eq!(
        get(get(&out, "connections_source"), "option").as_str(),
        Some("console_provider_ids")
    );
    let rows = list(&out, "connections");
    let ids: Vec<&str> = rows
        .iter()
        .map(|r| get(r, "id").as_str().unwrap())
        .collect();
    assert_eq!(ids, ["opt-a", "opt-b"]);
    assert_eq!(get(&rows[0], "label").as_str(), Some("opt-a"));
    assert!(
        strings(&out, "errors").is_empty(),
        "{:?}",
        strings(&out, "errors")
    );
    assert!(text(get(get(&out, "diffs"), "config")).contains("opt-b"));
    // A preview writes no config.
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn without_the_option_the_connections_come_from_the_config() {
    let f = with_key_file();
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    assert_eq!(source(&out), ("config".to_string(), Vec::new()));
}

#[test]
fn apply_saves_the_plugin_option_ids_as_the_connections() {
    let f = with_key_file();
    with_plugin_ids(&f, "opt-a,opt-b");
    let out = apply(
        &f.env,
        &no_connections(&f),
        &repo(&f, false),
        &never_written,
    );
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let saved = config::load(&f.env).unwrap().unwrap();
    let ids: Vec<(&str, &str)> = saved
        .connections
        .iter()
        .map(|c| (c.id.as_str(), c.label.as_str()))
        .collect();
    assert_eq!(ids, [("opt-a", "opt-a"), ("opt-b", "opt-b")]);
}

#[test]
fn a_connection_argument_is_refused_while_the_plugin_option_controls_the_list() {
    let f = with_key_file();
    with_plugin_ids(&f, "opt-a");
    let out = preview(&f.env, &args(&f), &repo(&f, false), &no_go);
    let errors = strings(&out, "errors").join("\n");
    assert!(errors.contains("console_provider_ids"), "{errors}");
    assert!(errors.contains("--connection"), "{errors}");
    let applied = apply(&f.env, &args(&f), &repo(&f, false), &never_written);
    assert_eq!(get(&applied, "ok").as_bool(), Some(false));
    assert!(!config::config_path(&f.env).exists());
}

#[test]
fn go_with_plugin_option_ids_keeps_the_console_roles() {
    let f = with_key_file();
    with_plugin_ids(&f, "opt-a");
    let mut a = no_connections(&f);
    a.go = true;
    let out = apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(get(&out, "ok").as_bool(), Some(true), "{}", text(&out));
    let saved = config::load(&f.env).unwrap().unwrap();
    assert_eq!(saved.roles[&Role::Default].endpoint, Endpoint::Console);
    assert_eq!(saved.roles[&Role::Bulk].endpoint, Endpoint::Go);
}

#[test]
fn setup_with_plugin_ids_leaves_the_claude_code_settings_alone() {
    let f = with_key_file();
    let settings = f.home.join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, "{\"theme\": \"dark\"}\n").unwrap();
    with_plugin_ids(&f, "opt-a");
    let a = no_connections(&f);
    preview(&f.env, &a, &repo(&f, false), &no_go);
    apply(&f.env, &a, &repo(&f, false), &never_written);
    assert_eq!(
        fs::read_to_string(&settings).unwrap(),
        "{\"theme\": \"dark\"}\n"
    );
}
