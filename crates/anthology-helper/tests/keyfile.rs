//! Key file checks. A key value never appears in a message: the canary is built at run time and the
//! assertions print only a form number.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use anthology_core::Env;
use anthology_helper::keyfile::{KeyFileError, check_key_file, find_key_files, key_dir, read_key};

const VAR: &str = "OPENCODE_API_KEY";

fn canary() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1);
    format!("{}-{}-{}", "canary", std::process::id(), nanos)
}

fn env_for(home: &Path) -> Env {
    Env::default().with_os("HOME", home)
}

/// A key folder (mode 0700) under a fresh home, and the env that finds it.
fn setup(home: &Path) -> (Env, std::path::PathBuf) {
    let env = env_for(home);
    let dir = key_dir(&env);
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    (env, dir)
}

fn put(dir: &Path, name: &str, body: &str, mode: u32) {
    let p = dir.join(name);
    fs::write(&p, body).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn key_dir_is_under_the_helper_config_folder() {
    let env = env_for(Path::new("/home/someone"));
    assert_eq!(
        key_dir(&env),
        Path::new("/home/someone/.config/anthology-helper")
    );
}

#[test]
fn check_refuses_missing_and_wrong_mode() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::Missing)
    ));
    put(&dir, "k.env", &format!("{VAR}={}\n", canary()), 0o644);
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::BadMode(0o644))
    ));
    assert!(matches!(
        read_key(&env, "k.env", VAR),
        Err(KeyFileError::BadMode(0o644))
    ));
    fs::set_permissions(dir.join("k.env"), fs::Permissions::from_mode(0o600)).unwrap();
    let info = check_key_file(&env, "k.env", VAR).unwrap();
    assert_eq!(info.path, dir.join("k.env"));
    assert!(info.dir_mode_ok);
}

#[test]
fn a_loose_key_folder_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    put(&dir, "k.env", &format!("{VAR}={}\n", canary()), 0o600);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::BadDirMode(0o755))
    ));
    assert!(matches!(
        read_key(&env, "k.env", VAR),
        Err(KeyFileError::BadDirMode(0o755))
    ));
    let msg = read_key(&env, "k.env", VAR).unwrap_err().to_string();
    assert!(msg.contains("755") && !msg.contains("canary"));
}

#[test]
fn a_missing_key_folder_is_missing() {
    let home = tempfile::tempdir().unwrap();
    let env = env_for(home.path());
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::Missing)
    ));
    fs::create_dir(home.path().join(".config")).unwrap();
    assert!(matches!(
        read_key(&env, "k.env", VAR),
        Err(KeyFileError::Missing)
    ));
}

#[test]
fn a_linked_key_folder_or_parent_is_refused() {
    // The key folder is a link to a good folder.
    let home = tempfile::tempdir().unwrap();
    let real = tempfile::tempdir().unwrap();
    put(
        real.path(),
        "k.env",
        &format!("{VAR}={}\n", canary()),
        0o600,
    );
    fs::set_permissions(real.path(), fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(home.path().join(".config")).unwrap();
    symlink(real.path(), key_dir(&env_for(home.path()))).unwrap();
    let env = env_for(home.path());
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::Link)
    ));
    assert!(matches!(
        read_key(&env, "k.env", VAR),
        Err(KeyFileError::Link)
    ));

    // A folder above it is a link.
    let home = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let env = env_for(home.path());
    let inner = other.path().join("anthology-helper");
    fs::create_dir(&inner).unwrap();
    fs::set_permissions(&inner, fs::Permissions::from_mode(0o700)).unwrap();
    put(&inner, "k.env", &format!("{VAR}={}\n", canary()), 0o600);
    symlink(other.path(), home.path().join(".config")).unwrap();
    assert!(matches!(
        check_key_file(&env, "k.env", VAR),
        Err(KeyFileError::Link)
    ));
}

#[test]
fn a_home_folder_reached_through_a_link_is_allowed() {
    let real = tempfile::tempdir().unwrap();
    let (_, dir) = setup(real.path());
    put(&dir, "k.env", &format!("{VAR}={}\n", canary()), 0o600);
    let via = tempfile::tempdir().unwrap();
    let link = via.path().join("home");
    symlink(real.path(), &link).unwrap();
    let info = check_key_file(&env_for(&link), "k.env", VAR).unwrap();
    assert!(info.dir_mode_ok);
}

#[test]
fn a_link_or_a_folder_is_not_a_key_file() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    put(&dir, "real.env", &format!("{VAR}={}\n", canary()), 0o600);
    symlink(dir.join("real.env"), dir.join("link.env")).unwrap();
    fs::create_dir(dir.join("d.env")).unwrap();
    assert!(matches!(
        check_key_file(&env, "link.env", VAR),
        Err(KeyFileError::Link)
    ));
    assert!(matches!(
        read_key(&env, "link.env", VAR),
        Err(KeyFileError::Link)
    ));
    assert!(matches!(
        check_key_file(&env, "d.env", VAR),
        Err(KeyFileError::NotRegular)
    ));
}

#[test]
fn read_accepts_export_quotes_and_crlf() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    let c = canary();
    let forms = [
        format!("{VAR}={c}\n"),
        format!("export {VAR}={c}\n"),
        format!("{VAR}=\"{c}\"\n"),
        format!("export   {VAR}='{c}'\r\n"),
        format!("# note\r\nOTHER=x\r\n{VAR}={c}\r\n"),
        format!("{VAR}={c}"),
    ];
    for (i, body) in forms.iter().enumerate() {
        put(&dir, "k.env", body, 0o600);
        let s = read_key(&env, "k.env", VAR).unwrap();
        assert!(s.expose() == c, "form {i}");
    }
}

#[test]
fn the_first_matching_line_wins_and_an_empty_value_is_missing() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    let c = canary();
    put(&dir, "k.env", &format!("{VAR}={c}\n{VAR}=second\n"), 0o600);
    assert!(read_key(&env, "k.env", VAR).unwrap().expose() == c);
    for body in [
        format!("{VAR}=\n"),
        format!("{VAR}=\"\"\n"),
        "OTHER=1\n".to_string(),
        format!("X{VAR}=1\n"),
    ] {
        put(&dir, "k.env", &body, 0o600);
        assert!(
            matches!(
                read_key(&env, "k.env", VAR),
                Err(KeyFileError::VarMissing(v)) if v == VAR
            ),
            "{body:?}"
        );
    }
}

#[test]
fn secret_debug_is_redacted() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    put(&dir, "k.env", &format!("{VAR}={}\n", canary()), 0o600);
    let s = read_key(&env, "k.env", VAR).unwrap();
    assert!(!format!("{s:?}").contains("canary"));
    assert!(!format!("{s}").contains("canary"));
    assert_eq!(format!("{s:?}"), "[redacted]");
    assert_eq!(format!("{s}"), "[redacted]");
}

#[test]
fn an_error_message_never_holds_the_value() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    put(&dir, "k.env", &format!("OTHER={}\n", canary()), 0o644);
    let e = read_key(&env, "k.env", VAR).unwrap_err();
    assert!(!e.to_string().contains("canary"));
    fs::set_permissions(dir.join("k.env"), fs::Permissions::from_mode(0o600)).unwrap();
    let e = read_key(&env, "k.env", VAR).unwrap_err();
    assert!(!e.to_string().contains("canary"));
}

#[test]
fn find_lists_names_never_values() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    let c = canary();
    put(
        &dir,
        "a.env",
        &format!("export OPENCODE_API_KEY=\"{c}\"\r\n"),
        0o600,
    );
    put(&dir, "b.env", "OTHER=1\n", 0o600);
    put(&dir, "c.txt", &format!("OPENCODE_API_KEY={c}\n"), 0o600);
    put(
        &dir,
        "d.env",
        &format!("OPENCODE_GO_KEY={c}\nOPENCODEKEY={c}\nXOPENCODE_A_KEY={c}\n"),
        0o600,
    );
    symlink(dir.join("a.env"), dir.join("e.env")).unwrap();
    fs::create_dir(dir.join("f.env")).unwrap();
    let found = find_key_files(&env);
    assert_eq!(
        found,
        vec![
            ("a.env".to_string(), "OPENCODE_API_KEY".to_string()),
            ("d.env".to_string(), "OPENCODE_GO_KEY".to_string()),
        ]
    );
    assert!(!format!("{found:?}").contains("canary"));
}

#[test]
fn find_returns_nothing_without_a_key_folder() {
    let home = tempfile::tempdir().unwrap();
    assert!(find_key_files(&env_for(home.path())).is_empty());
}

#[test]
fn a_bad_file_name_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    // A real file that `../x.env` would reach if the name were not checked.
    put(
        home.path(),
        "x.env",
        &format!("{VAR}={}\n", canary()),
        0o600,
    );
    put(&dir, "x.env", &format!("{VAR}={}\n", canary()), 0o600);
    for name in ["../x.env", "a/b.env", "x", "x.txt", ".env", "", "a b.env"] {
        assert!(
            matches!(check_key_file(&env, name, VAR), Err(KeyFileError::BadName)),
            "{name:?}"
        );
        assert!(
            matches!(read_key(&env, name, VAR), Err(KeyFileError::BadName)),
            "{name:?}"
        );
    }
}

#[test]
fn a_bad_variable_name_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let (env, dir) = setup(home.path());
    put(&dir, "k.env", &format!("{VAR}={}\n", canary()), 0o600);
    for var in ["", "a b", "X;Y", "x", "1X", "A=B"] {
        assert!(
            matches!(
                check_key_file(&env, "k.env", var),
                Err(KeyFileError::VarMissing(_))
            ),
            "{var:?}"
        );
    }
}
