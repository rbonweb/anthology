//! The helper's config: shipped defaults, ids, validation and the private file. The provider ids
//! below are test data; they never appear in `src/`.

use std::os::unix::fs::PermissionsExt;

use anthology_core::Env;
use anthology_helper::config::{
    self, Connection, DEFAULT_READ_LIMIT, DEFAULT_REVIEW_LINES, DEFAULT_STALL_SECS,
    DEFAULT_START_SECS, EngineKind, HelperConfig, Mode, QuotaBehavior, Role, RoleSpec,
};
use anthology_helper::pairing::Endpoint;

fn conn(id: &str) -> Connection {
    Connection {
        id: id.to_string(),
        label: format!("account {id}"),
        enabled: true,
    }
}

fn env_in(dir: &tempfile::TempDir) -> Env {
    Env::default().with("CLAUDE_CONFIG_DIR", dir.path().to_str().unwrap())
}

fn sample(go: bool) -> HelperConfig {
    config::defaults("opencode.env", "OPENCODE_API_KEY", vec![conn("p1")], go)
}

#[test]
fn defaults_are_the_evaluation_picks() {
    let with_go = sample(true);
    let d = &with_go.roles[&Role::Default];
    assert_eq!(
        (d.endpoint, d.engine, d.model.as_str()),
        (
            Endpoint::Console,
            EngineKind::ClaudeCode,
            "claude-haiku-5-5"
        )
    );
    let f = &with_go.roles[&Role::Fallback];
    assert_eq!(
        (f.endpoint, f.model.as_str()),
        (Endpoint::Console, "claude-sonnet-5-5")
    );
    let b = &with_go.roles[&Role::Bulk];
    assert_eq!(
        (b.endpoint, b.model.as_str()),
        (Endpoint::Go, "glm-5.3-flash")
    );
    assert!(!with_go.roles.contains_key(&Role::Harder));

    let without_go = sample(false);
    assert!(!without_go.roles.contains_key(&Role::Bulk));
    assert!(!without_go.roles.contains_key(&Role::Harder));
    assert_eq!(without_go.roles.len(), 2);

    assert_eq!(with_go.key_file, "opencode.env");
    assert_eq!(with_go.key_var, "OPENCODE_API_KEY");
    assert_eq!(with_go.connections, vec![conn("p1")]);
    assert_eq!(with_go.quota, QuotaBehavior::Wait);
    assert_eq!(with_go.stall_secs, DEFAULT_STALL_SECS);
    assert_eq!(with_go.start_secs, DEFAULT_START_SECS);
    assert_eq!(with_go.read_limit_bytes, DEFAULT_READ_LIMIT);
    assert_eq!(with_go.review_lines, DEFAULT_REVIEW_LINES);
    assert_eq!(
        (
            DEFAULT_STALL_SECS,
            DEFAULT_START_SECS,
            DEFAULT_READ_LIMIT,
            DEFAULT_REVIEW_LINES
        ),
        (300, 120, 409_600, 200)
    );
}

#[test]
fn the_shipped_defaults_are_valid() {
    assert_eq!(config::validate(&sample(true)), Vec::<String>::new());
    assert_eq!(config::validate(&sample(false)), Vec::<String>::new());
}

#[test]
fn model_id_prefixes_only_console() {
    let c = conn("p1");
    let console = RoleSpec {
        endpoint: Endpoint::Console,
        engine: EngineKind::ClaudeCode,
        model: "claude-haiku-5-5".to_string(),
    };
    let go = RoleSpec {
        endpoint: Endpoint::Go,
        engine: EngineKind::ClaudeCode,
        model: "glm-5.3-flash".to_string(),
    };
    assert_eq!(config::model_id(&console, Some(&c)), "p1/claude-haiku-5-5");
    assert_eq!(config::model_id(&go, Some(&c)), "glm-5.3-flash");
    assert_eq!(config::model_id(&go, None), "glm-5.3-flash");
}

#[test]
fn names_parse_back() {
    for r in [Role::Default, Role::Fallback, Role::Bulk, Role::Harder] {
        assert_eq!(Role::parse(r.name()), Some(r));
    }
    for m in [Mode::Write, Mode::Read] {
        assert_eq!(Mode::parse(m.name()), Some(m));
    }
    assert_eq!(Role::Harder.name(), "harder");
    assert_eq!(Mode::Read.name(), "read");
    assert_eq!(EngineKind::ClaudeCode.name(), "claude-code");
    assert_eq!(QuotaBehavior::SonnetNow.name(), "sonnet");
    assert_eq!(QuotaBehavior::parse("wait"), Some(QuotaBehavior::Wait));
    assert_eq!(Role::parse("backup"), None);
    assert_eq!(Mode::parse(""), None);
}

#[test]
fn save_then_load_round_trips_with_private_modes() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    assert_eq!(config::load(&env), Ok(None));

    let mut cfg = sample(true);
    cfg.connections.push(Connection {
        id: "p2".to_string(),
        label: "second \"quoted\" é".to_string(),
        enabled: false,
    });
    cfg.roles.insert(
        Role::Harder,
        RoleSpec {
            endpoint: Endpoint::Console,
            engine: EngineKind::ClaudeCode,
            model: "claude-opus-5-5".to_string(),
        },
    );
    cfg.quota = QuotaBehavior::SonnetNow;
    cfg.stall_secs = 17;
    cfg.start_secs = 18;
    cfg.read_limit_bytes = 19;
    cfg.review_lines = 20;
    config::save(&env, &cfg).unwrap();

    assert_eq!(config::load(&env).unwrap(), Some(cfg.clone()));

    let folder = config::helper_dir(&env);
    let file = config::config_path(&env);
    assert_eq!(folder, dir.path().join("anthology").join("helper"));
    assert_eq!(file, folder.join("config.json"));
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&folder), 0o700);
    assert_eq!(mode(&file), 0o600);

    // A second save over a folder that someone widened narrows it again.
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    config::save(&env, &cfg).unwrap();
    assert_eq!(mode(&folder), 0o700);
}

#[test]
fn the_json_has_the_documented_shape() {
    let text = config::to_json(&sample(false));
    let v = anthology_pycompat::json::loads(&text).unwrap();
    let o = v.as_object().unwrap();
    assert_eq!(o.get("version").and_then(|v| v.as_i64()), Some(1));
    assert_eq!(
        o.get("key_file").and_then(|v| v.as_str()),
        Some("opencode.env")
    );
    assert_eq!(
        o.get("key_var").and_then(|v| v.as_str()),
        Some("OPENCODE_API_KEY")
    );
    assert_eq!(o.get("quota").and_then(|v| v.as_str()), Some("wait"));
    assert_eq!(o.get("stall_secs").and_then(|v| v.as_i64()), Some(300));
    assert_eq!(o.get("start_secs").and_then(|v| v.as_i64()), Some(120));
    assert_eq!(
        o.get("read_limit_bytes").and_then(|v| v.as_i64()),
        Some(409_600)
    );
    assert_eq!(o.get("review_lines").and_then(|v| v.as_i64()), Some(200));
    let conns = o.get("connections").and_then(|v| v.as_array()).unwrap();
    let c = conns[0].as_object().unwrap();
    assert_eq!(c.get("id").and_then(|v| v.as_str()), Some("p1"));
    assert_eq!(c.get("enabled").and_then(|v| v.as_bool()), Some(true));
    let roles = o.get("roles").and_then(|v| v.as_object()).unwrap();
    let d = roles.get("default").and_then(|v| v.as_object()).unwrap();
    assert_eq!(d.get("endpoint").and_then(|v| v.as_str()), Some("console"));
    assert_eq!(
        d.get("engine").and_then(|v| v.as_str()),
        Some("claude-code")
    );
    assert_eq!(
        d.get("model").and_then(|v| v.as_str()),
        Some("claude-haiku-5-5")
    );
}

#[test]
fn validate_names_a_go_claude_role() {
    let mut cfg = sample(true);
    cfg.roles.insert(
        Role::Harder,
        RoleSpec {
            endpoint: Endpoint::Go,
            engine: EngineKind::ClaudeCode,
            model: "claude-sonnet-5-5".to_string(),
        },
    );
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("harder"), "{problems:?}");
    assert!(
        problems[0].contains("the go endpoint never runs a Claude model (claude-sonnet-5-5)"),
        "{problems:?}"
    );

    let mut cfg = sample(true);
    cfg.roles.get_mut(&Role::Default).unwrap().model = "glm-5.3-flash".to_string();
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("default"), "{problems:?}");
    assert!(
        problems[0].contains("the console endpoint runs Claude models only"),
        "{problems:?}"
    );
}

#[test]
fn validate_refuses_bad_names() {
    for id in ["", "-x", ".x", "a b", "a/b", "é", &"a".repeat(65), "x\n"] {
        let mut cfg = sample(false);
        cfg.connections[0].id = id.to_string();
        assert!(
            config::validate(&cfg)
                .iter()
                .any(|p| p.contains("connection id")),
            "{id:?}"
        );
    }
    for id in ["a", "A9", "p1", "a.b_c-d", &"a".repeat(64)] {
        let mut cfg = sample(false);
        cfg.connections[0].id = id.to_string();
        assert_eq!(config::validate(&cfg), Vec::<String>::new(), "{id:?}");
    }

    for file in [
        "", "key", "key.txt", ".env", "a/b.env", "../k.env", "k.env\n", "a b.env", "k.env/",
    ] {
        let mut cfg = sample(false);
        cfg.key_file = file.to_string();
        assert!(
            config::validate(&cfg)
                .iter()
                .any(|p| p.contains("key_file")),
            "{file:?}"
        );
    }
    for file in ["k.env", "a.b-c_d.env", "9.env"] {
        let mut cfg = sample(false);
        cfg.key_file = file.to_string();
        assert_eq!(config::validate(&cfg), Vec::<String>::new(), "{file:?}");
    }

    for var in ["", "lower", "1A", "A-B", "A B", "A\n", "Ab"] {
        let mut cfg = sample(false);
        cfg.key_var = var.to_string();
        assert!(
            config::validate(&cfg).iter().any(|p| p.contains("key_var")),
            "{var:?}"
        );
    }
    for var in ["K", "_K", "OPENCODE_API_KEY", "A1_B2"] {
        let mut cfg = sample(false);
        cfg.key_var = var.to_string();
        assert_eq!(config::validate(&cfg), Vec::<String>::new(), "{var:?}");
    }
}

#[test]
fn validate_needs_a_source() {
    let mut cfg = sample(false);
    cfg.connections[0].enabled = false;
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("enabled connection"), "{problems:?}");

    cfg.connections.clear();
    assert_eq!(config::validate(&cfg).len(), 1);

    // A go role is a source of its own.
    let cfg = sample(true);
    let mut go_only = cfg.clone();
    go_only.connections.clear();
    go_only.roles.remove(&Role::Default);
    go_only.roles.remove(&Role::Fallback);
    assert_eq!(config::validate(&go_only), Vec::<String>::new());
}

#[test]
fn unknown_keys_in_the_file_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    let cfg = sample(true);
    let text = config::to_json(&cfg);
    // Add a new key at the top, one inside a connection and one inside a role.
    let text = text
        .replacen("{", "{\n  \"future\": [1, 2],", 1)
        .replacen("\"label\"", "\"extra\": true, \"label\"", 1)
        .replacen("\"engine\"", "\"tuning\": 3, \"engine\"", 1);
    std::fs::create_dir_all(config::helper_dir(&env)).unwrap();
    std::fs::write(config::config_path(&env), text).unwrap();
    assert_eq!(config::load(&env).unwrap(), Some(cfg));
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_not_a_default() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    std::fs::create_dir_all(config::helper_dir(&env)).unwrap();
    let bad = |text: &str| {
        std::fs::write(config::config_path(&env), text).unwrap();
        config::load(&env)
    };
    assert!(bad("").is_err());
    assert!(bad("not json").is_err());
    assert!(bad("[]").is_err());
    assert!(bad("{\"version\":2}").is_err());
    let good = config::to_json(&sample(true));
    assert!(bad(&good.replace("\"console\"", "\"nowhere\"")).is_err());
    assert!(bad(&good.replace("\"claude-code\"", "\"other\"")).is_err());
    assert!(bad(&good.replace("\"wait\"", "\"later\"")).is_err());
    assert!(bad(&good.replace("\"enabled\": true", "\"enabled\": 1")).is_err());
    assert!(bad(&good.replace("\"stall_secs\": 300", "\"stall_secs\": -1")).is_err());
    assert!(bad(&good).is_ok());
}

#[test]
fn a_config_that_is_a_link_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    std::fs::create_dir_all(config::helper_dir(&env)).unwrap();
    let elsewhere = dir.path().join("elsewhere.json");
    std::fs::write(&elsewhere, config::to_json(&sample(true))).unwrap();
    std::os::unix::fs::symlink(&elsewhere, config::config_path(&env)).unwrap();
    assert!(config::load(&env).is_err());
}

#[test]
fn validate_refuses_a_slash_in_a_role_model() {
    let mut cfg = sample(true);
    cfg.roles.get_mut(&Role::Default).unwrap().model = "p1/claude-haiku-5-5".to_string();
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("role default") && problems[0].contains("bare name"),
        "{problems:?}"
    );
}

#[test]
fn validate_refuses_a_bad_model_name_in_a_role() {
    let mut cfg = sample(true);
    cfg.roles.get_mut(&Role::Bulk).unwrap().model = " claude-x".to_string();
    let problems = config::validate(&cfg);
    assert!(
        problems
            .iter()
            .any(|p| p.contains("role bulk") && p.contains("the model name is not valid")),
        "{problems:?}"
    );
}

#[test]
fn validate_wants_a_connection_for_a_console_role() {
    // A go role is a source, but the console roles beside it still have no connection.
    let mut cfg = sample(true);
    cfg.connections.clear();
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("default, fallback") && problems[0].contains("enabled connection"),
        "{problems:?}"
    );

    // Console roles removed: the go role alone is enough.
    cfg.roles.remove(&Role::Default);
    cfg.roles.remove(&Role::Fallback);
    assert_eq!(config::validate(&cfg), Vec::<String>::new());

    // No roles and no connection: nothing to run on.
    cfg.roles.clear();
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("nothing to run on"), "{problems:?}");
}

#[test]
fn validate_refuses_duplicate_ids_and_control_characters_in_labels() {
    let mut cfg = sample(false);
    cfg.connections.push(conn("p1"));
    let problems = config::validate(&cfg);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("listed twice"), "{problems:?}");

    for label in ["a\nb", "a\tb", "a\u{1b}[31m", "a\u{0}"] {
        let mut cfg = sample(false);
        cfg.connections[0].label = label.to_string();
        let problems = config::validate(&cfg);
        assert_eq!(problems.len(), 1, "{label:?}: {problems:?}");
        assert!(problems[0].contains("label"), "{problems:?}");
    }
}

#[test]
fn an_unknown_role_in_the_file_is_named_in_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    std::fs::create_dir_all(config::helper_dir(&env)).unwrap();
    let text = config::to_json(&sample(true)).replace("\"bulk\"", "\"backup\"");
    std::fs::write(config::config_path(&env), text).unwrap();
    let err = config::load(&env).unwrap_err();
    assert!(err.contains("unknown role \"backup\""), "{err}");
}

#[test]
fn an_oversized_file_names_the_size_limit() {
    let dir = tempfile::tempdir().unwrap();
    let env = env_in(&dir);
    std::fs::create_dir_all(config::helper_dir(&env)).unwrap();
    // Exactly at the bound still loads: pad with spaces after the JSON.
    let mut bytes = config::to_json(&sample(true)).into_bytes();
    bytes.resize(1 << 20, b' ');
    std::fs::write(config::config_path(&env), &bytes).unwrap();
    assert!(config::load(&env).unwrap().is_some());
    bytes.push(b' ');
    std::fs::write(config::config_path(&env), &bytes).unwrap();
    let err = config::load(&env).unwrap_err();
    assert!(err.contains("1048576-byte limit"), "{err}");
}
