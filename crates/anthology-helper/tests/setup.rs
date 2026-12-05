//! `helper setup preview|apply` (Task 24). No call leaves the machine: `detect` is a closure, and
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
use anthology_helper::setup::{Repo, SetupArgs, apply, preview};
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
fn says_holds_the_eight_statements_word_for_word() {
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
    assert!(get(check, "reason").as_str().unwrap().starts_with("auth:"));
    assert!(!text(&out).contains(&f.key));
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
    for model in ["glm-5.3-flash", "claude-haiku-5-5"] {
        assert!(terms::note(model).unwrap().chars().count() <= 60);
    }
}
