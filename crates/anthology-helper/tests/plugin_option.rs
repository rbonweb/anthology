//! The Console provider ids as a plugin option: how the value is read, checked and synced into the
//! helper's own files. The ids below are test data; they never appear in `src/`.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anthology_core::Env;
use anthology_helper::config::{self, Connection, HelperConfig};
use anthology_helper::plugin_option::{self, OPTION_ENV, OPTION_KEY, SyncError};
use anthology_helper::status;
use std::time::{Duration, Instant};

fn conn(id: &str, label: &str, enabled: bool) -> Connection {
    Connection {
        id: id.to_string(),
        label: label.to_string(),
        enabled,
    }
}

/// A home that stands in for the user's: Claude Code's config folder is `<dir>/cfg`, so the
/// settings file the tests guard is `<dir>/cfg/settings.json`.
struct Fx {
    dir: tempfile::TempDir,
    env: Env,
}

fn fx() -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("HOME", dir.path())
        .with_os("CLAUDE_CONFIG_DIR", dir.path().join("cfg"));
    Fx { dir, env }
}

impl Fx {
    fn with_option(&self, value: &str) -> Env {
        self.env.clone().with(OPTION_ENV, value)
    }

    fn save(&self, cfg: &HelperConfig) {
        config::save(&self.env, cfg).unwrap();
    }

    fn config(&self) -> HelperConfig {
        config::load(&self.env).unwrap().unwrap()
    }

    fn ids(&self) -> Vec<(String, String, bool)> {
        self.config()
            .connections
            .into_iter()
            .map(|c| (c.id, c.label, c.enabled))
            .collect()
    }

    fn config_bytes(&self) -> Vec<u8> {
        fs::read(config::config_path(&self.env)).unwrap()
    }

    /// The user's Claude Code settings files, with text a write would change.
    fn guard_settings(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let cfg = self.dir.path().join("cfg");
        fs::create_dir_all(&cfg).unwrap();
        let files = [
            cfg.join("settings.json"),
            self.dir.path().join(".claude.json"),
        ];
        files
            .into_iter()
            .map(|f| {
                let text = b"{\"pluginConfigs\": {\"anthology@market\": {\"options\": {}}}}\n";
                fs::write(&f, text).unwrap();
                (f, text.to_vec())
            })
            .collect()
    }
}

fn assert_unchanged(files: &[(PathBuf, Vec<u8>)]) {
    for (path, text) in files {
        assert_eq!(&fs::read(path).unwrap(), text, "{} changed", path.display());
    }
}

fn base() -> HelperConfig {
    config::defaults(
        "opencode.env",
        "OPENCODE_API_KEY",
        vec![conn("old-one", "Old", true)],
        false,
    )
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

#[test]
fn the_option_is_named_for_the_manifest_and_the_hook_env() {
    assert_eq!(OPTION_KEY, "console_provider_ids");
    assert_eq!(OPTION_ENV, "CLAUDE_PLUGIN_OPTION_CONSOLE_PROVIDER_IDS");
}

#[test]
fn ids_are_split_on_commas_and_trimmed_in_order() {
    let ids = plugin_option::parse_ids(" alpha-1 ,beta.2,, gamma_3 ,").unwrap();
    assert_eq!(ids, ["alpha-1", "beta.2", "gamma_3"]);
    assert_eq!(plugin_option::parse_ids("").unwrap(), Vec::<String>::new());
    assert_eq!(
        plugin_option::parse_ids("  , ").unwrap(),
        Vec::<String>::new()
    );
}

#[test]
fn an_id_is_checked_by_the_rule_connections_add_uses() {
    for bad in ["has space", "-leading", "a/b", "é", &"x".repeat(65)] {
        let err = plugin_option::parse_ids(&format!("fine,{bad}")).unwrap_err();
        assert!(err.contains(OPTION_KEY), "{err}");
        assert!(err.contains("1 to 64 letters"), "{err}");
    }
    let err = plugin_option::parse_ids("same,other,same").unwrap_err();
    assert!(err.contains("listed twice"), "{err}");
    // The longest allowed id passes.
    assert!(plugin_option::parse_ids(&"x".repeat(64)).is_ok());
}

#[test]
fn a_set_option_becomes_the_connection_list_in_its_order() {
    let f = fx();
    f.save(&base());
    plugin_option::sync(&f.with_option("second, first")).unwrap();
    // Labels default to the ids, and every new connection is enabled.
    assert_eq!(
        f.ids(),
        [
            ("second".to_string(), "second".to_string(), true),
            ("first".to_string(), "first".to_string(), true)
        ]
    );
    assert_eq!(plugin_option::stored(&f.env), ["second", "first"]);
    assert!(plugin_option::controls_list(&f.env));
}

#[test]
fn a_kept_id_keeps_its_label_and_enabled_flag_and_a_dropped_id_loses_its_mark() {
    let f = fx();
    let mut cfg = base();
    cfg.connections = vec![
        conn("keep", "Main account", false),
        conn("drop", "Spare", true),
    ];
    f.save(&cfg);
    status::mark_failed(&f.env, "drop", "credit", 1).unwrap();
    status::mark_failed(&f.env, "keep", "quota", 2).unwrap();
    plugin_option::sync(&f.with_option("new-one,keep")).unwrap();
    assert_eq!(
        f.ids(),
        [
            ("new-one".to_string(), "new-one".to_string(), true),
            ("keep".to_string(), "Main account".to_string(), false)
        ]
    );
    let marks = status::failed(&f.env);
    assert!(marks.contains_key("keep"), "{marks:?}");
    assert!(!marks.contains_key("drop"), "{marks:?}");
}

#[test]
fn an_unset_option_changes_nothing_and_writes_nothing() {
    let f = fx();
    // No helper folder at all: nothing is made.
    plugin_option::sync(&f.env).unwrap();
    plugin_option::sync(&f.with_option("   ")).unwrap();
    assert!(!exists(&config::helper_dir(&f.env)));
    // A saved config keeps its own list, byte for byte.
    f.save(&base());
    let before = f.config_bytes();
    plugin_option::sync(&f.env).unwrap();
    assert_eq!(f.config_bytes(), before);
    assert!(!plugin_option::controls_list(&f.env));
    assert!(plugin_option::stored(&f.env).is_empty());
}

#[test]
fn clearing_the_option_gives_the_list_back_as_last_synced() {
    let f = fx();
    f.save(&base());
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    assert!(plugin_option::controls_list(&f.env));
    plugin_option::sync(&f.env).unwrap();
    assert!(!plugin_option::controls_list(&f.env));
    assert_eq!(
        f.ids().into_iter().map(|c| c.0).collect::<Vec<_>>(),
        ["one", "two"]
    );
}

#[test]
fn a_bad_id_is_one_error_and_syncs_nothing() {
    let f = fx();
    f.save(&base());
    plugin_option::sync(&f.with_option("good-1")).unwrap();
    let config_before = f.config_bytes();
    let stored_before = plugin_option::stored(&f.env);
    let err = plugin_option::sync(&f.with_option("good-1,has space,other"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("has space"), "{err}");
    assert!(!err.contains('\n'), "one line: {err}");
    assert_eq!(f.config_bytes(), config_before);
    assert_eq!(plugin_option::stored(&f.env), stored_before);
}

#[test]
fn syncing_twice_leaves_the_files_as_they_are() {
    let f = fx();
    f.save(&base());
    let env = f.with_option("one,two");
    plugin_option::sync(&env).unwrap();
    let key = |p: &Path| {
        let m = fs::metadata(p).unwrap();
        (m.ino(), m.mtime(), m.mtime_nsec(), fs::read(p).unwrap())
    };
    let store = config::helper_dir(&f.env).join("plugin-ids.json");
    let (cfg_path, cfg_before) = (
        config::config_path(&f.env),
        key(&config::config_path(&f.env)),
    );
    let store_before = key(&store);
    plugin_option::sync(&env).unwrap();
    assert_eq!(key(&cfg_path), cfg_before, "config.json was rewritten");
    assert_eq!(key(&store), store_before, "plugin-ids.json was rewritten");
}

#[test]
fn with_no_config_yet_the_ids_are_kept_for_setup() {
    let f = fx();
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    assert!(!exists(&config::config_path(&f.env)));
    assert_eq!(plugin_option::stored(&f.env), ["one", "two"]);
    let store = config::helper_dir(&f.env).join("plugin-ids.json");
    assert_eq!(
        fs::metadata(&store).unwrap().mode() & 0o777,
        0o600,
        "the store is private"
    );
}

#[test]
fn a_config_that_cannot_be_read_stops_the_sync_untouched() {
    let f = fx();
    f.save(&base());
    fs::write(config::config_path(&f.env), "{ not json").unwrap();
    let err = plugin_option::sync(&f.with_option("one"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("config.json"), "{err}");
    assert_eq!(f.config_bytes(), b"{ not json");
    assert!(plugin_option::stored(&f.env).is_empty());
}

#[test]
fn the_sync_never_writes_a_claude_code_settings_file() {
    let f = fx();
    let guarded = f.guard_settings();
    f.save(&base());
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    plugin_option::sync(&f.with_option("two")).unwrap();
    plugin_option::sync(&f.with_option("bad id")).unwrap_err();
    plugin_option::sync(&f.env).unwrap();
    assert_unchanged(&guarded);
    // The only new files are the helper's own.
    for entry in fs::read_dir(f.dir.path().join("cfg")).unwrap() {
        let name = entry.unwrap().file_name();
        assert!(
            name == "settings.json" || name == "anthology",
            "unexpected {name:?}"
        );
    }
}

#[test]
fn a_busy_config_lock_skips_the_sync_within_the_bound() {
    let f = fx();
    f.save(&base());
    let before = f.config_bytes();
    let held = config::lock(&f.env).unwrap().expect("a lock file");
    let start = Instant::now();
    let err = plugin_option::sync(&f.with_option("one,two")).unwrap_err();
    assert!(matches!(err, SyncError::Busy), "{err}");
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "the sync waited {:?}",
        start.elapsed()
    );
    assert_eq!(f.config_bytes(), before);
    assert!(plugin_option::stored(&f.env).is_empty());
    // Once the holder is done, the next sync goes through.
    drop(held);
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    assert_eq!(plugin_option::stored(&f.env), ["one", "two"]);
}

#[test]
fn the_config_lock_refuses_a_link_or_a_non_file_in_its_place() {
    let f = fx();
    f.save(&base());
    let mut name = config::config_path(&f.env).into_os_string();
    name.push(".lock");
    let lock = PathBuf::from(name);
    let target = f.dir.path().join("elsewhere");
    fs::write(&target, "x").unwrap();
    fs::remove_file(&lock).ok();
    std::os::unix::fs::symlink(&target, &lock).unwrap();
    assert!(config::lock(&f.env).is_err(), "followed a link");
    assert!(matches!(
        plugin_option::sync(&f.with_option("one")),
        Err(SyncError::Config(_))
    ));
    fs::remove_file(&lock).unwrap();
    fs::create_dir(&lock).unwrap();
    assert!(config::lock(&f.env).is_err(), "took a folder as a lock");
    assert_eq!(fs::read(&target).unwrap(), b"x");
}

#[test]
fn only_a_bad_option_gets_the_plugin_settings_advice() {
    let f = fx();
    f.save(&base());
    let bad = plugin_option::sync(&f.with_option("has space")).unwrap_err();
    assert!(matches!(bad, SyncError::BadOption(_)));
    let note = bad.note();
    assert!(note.contains("has space"), "{note}");
    assert!(note.contains("Configure options"), "{note}");
    assert!(note.contains("start a new session"), "{note}");
    // A config that cannot be read says to fix the config, not the option.
    fs::write(config::config_path(&f.env), "{ not json").unwrap();
    let broken = plugin_option::sync(&f.with_option("one")).unwrap_err();
    let note = broken.note();
    assert!(matches!(broken, SyncError::Config(_)));
    assert!(note.contains("config.json"), "{note}");
    assert!(!note.contains("Configure options"), "{note}");
    // A busy lock is a skip, with no advice about the ids.
    let note = SyncError::Busy.note();
    assert!(note.contains("another helper command"), "{note}");
    assert!(!note.contains("Configure options"), "{note}");
}

#[test]
fn an_echoed_bad_id_is_cut_to_64_characters() {
    let long = format!("{}!", "x".repeat(300));
    let err = plugin_option::parse_ids(&long).unwrap_err();
    assert!(err.contains(OPTION_KEY), "{err}");
    assert!(err.contains(&"x".repeat(64)), "{err}");
    assert!(!err.contains(&"x".repeat(65)), "{err}");
    assert!(!err.contains('\n'));
}

#[test]
fn a_sync_that_stopped_before_clearing_marks_is_healed_by_the_next_one() {
    let f = fx();
    // What a sync that saved the config and then stopped leaves: the list is already the
    // option's, the ids file is not written, and the dropped id still has its mark. A running
    // job can also mark a dropped id again after a sync.
    let mut cfg = base();
    cfg.connections = vec![conn("one", "One", true), conn("two", "Two", true)];
    f.save(&cfg);
    status::mark_failed(&f.env, "gone", "credit", 1).unwrap();
    status::mark_failed(&f.env, "two", "quota", 2).unwrap();
    let config_before = f.config_bytes();
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    assert_eq!(f.config_bytes(), config_before);
    let marks = status::failed(&f.env);
    assert!(!marks.contains_key("gone"), "{marks:?}");
    assert!(marks.contains_key("two"), "{marks:?}");
    assert_eq!(plugin_option::stored(&f.env), ["one", "two"]);
}

#[test]
fn a_sweep_with_no_stale_mark_writes_nothing() {
    let f = fx();
    f.save(&base());
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    status::mark_failed(&f.env, "one", "credit", 1).unwrap();
    let state = config::helper_dir(&f.env).join("connections-state.json");
    let key = |p: &Path| {
        let m = fs::metadata(p).unwrap();
        (m.ino(), m.mtime(), m.mtime_nsec(), fs::read(p).unwrap())
    };
    let before = key(&state);
    plugin_option::sync(&f.with_option("one,two")).unwrap();
    assert_eq!(key(&state), before, "connections-state.json was rewritten");
}
