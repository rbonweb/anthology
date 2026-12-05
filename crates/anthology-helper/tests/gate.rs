//! The session-start gate: the helper counts as ready only with a valid config and a usable key
//! file. The provider id below is test data; it never appears in `src/`.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anthology_core::Env;
use anthology_helper::config::{self, Connection, HelperConfig};
use anthology_helper::gate;

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        Home {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn env(&self) -> Env {
        Env::default()
            .with("HOME", self.dir.path().to_str().unwrap())
            .with(
                "CLAUDE_CONFIG_DIR",
                self.dir.path().join(".claude").to_str().unwrap(),
            )
    }

    fn key_dir(&self) -> std::path::PathBuf {
        self.dir.path().join(".config/anthology-helper")
    }

    fn key_file(&self, name: &str, text: &str, mode: u32) {
        let dir = self.key_dir();
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
    }
}

fn good() -> HelperConfig {
    config::defaults(
        "opencode.env",
        "OPENCODE_API_KEY",
        vec![Connection {
            id: "p1".to_string(),
            label: "account p1".to_string(),
            enabled: true,
        }],
        false,
    )
}

fn save(h: &Home, cfg: &HelperConfig) {
    config::save(&h.env(), cfg).unwrap();
}

fn assert_ready(h: &Home, want: bool, why: &str) {
    assert_eq!(gate::config_ready(&h.env()), want, "{why}");
}

#[test]
fn config_ready_needs_a_valid_config_and_key_file() {
    let h = Home::new();
    assert_ready(&h, false, "no config at all");

    save(&h, &good());
    assert_ready(&h, false, "a config but no key file");

    h.key_file("opencode.env", "OPENCODE_API_KEY=canary-1\n", 0o644);
    assert_ready(&h, false, "a key file that others can read");

    h.key_file("opencode.env", "OTHER_VAR=canary-1\n", 0o600);
    assert_ready(&h, false, "a key file without the named variable");

    h.key_file("opencode.env", "OPENCODE_API_KEY=\n", 0o600);
    assert_ready(&h, false, "a key file whose variable is empty");

    h.key_file(
        "opencode.env",
        "export OPENCODE_API_KEY=\"canary-1\"\r\n",
        0o600,
    );
    assert_ready(&h, true, "a valid config and a usable key file");

    let mut bad = good();
    bad.roles.get_mut(&config::Role::Default).unwrap().model = "glm-5.3-flash".to_string();
    save(&h, &bad);
    assert_ready(&h, false, "a config the pairing rule refuses");

    let mut no_conn = good();
    no_conn.connections.clear();
    save(&h, &no_conn);
    assert_ready(&h, false, "a config with nothing to run on");

    save(&h, &good());
    assert_ready(&h, true, "the good config again");
}

#[test]
fn config_ready_is_false_for_a_config_that_does_not_parse() {
    let h = Home::new();
    h.key_file("opencode.env", "OPENCODE_API_KEY=canary-1\n", 0o600);
    let path = config::config_path(&h.env());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{not json").unwrap();
    assert_ready(&h, false, "a broken config file");
}

#[test]
fn config_ready_refuses_a_key_file_that_is_a_link() {
    let h = Home::new();
    save(&h, &good());
    let real: &Path = &h.dir.path().join("elsewhere.env");
    fs::write(real, "OPENCODE_API_KEY=canary-1\n").unwrap();
    fs::set_permissions(real, fs::Permissions::from_mode(0o600)).unwrap();
    fs::create_dir_all(h.key_dir()).unwrap();
    std::os::unix::fs::symlink(real, h.key_dir().join("opencode.env")).unwrap();
    assert_ready(&h, false, "a link in place of the key file");
}
