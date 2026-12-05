//! The one lock on `config.json` that `helper connections` and `helper setup apply` share, so a
//! change made by one is not lost to the other.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::OpenOptionsExt;

use anthology_core::Env;
use anthology_helper::config;

/// An exclusive lock on `<config>.lock`, the same file naming the store uses, held until the
/// guard drops. `None` when the helper folder does not exist yet: there is no config to change or
/// lose, and the load or save that follows says so (or creates the folder).
pub(super) fn lock_config(env: &Env) -> Result<Option<File>, String> {
    let mut name = config::config_path(env).into_os_string();
    name.push(".lock");
    let opened = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(&name);
    match opened {
        Ok(file) => {
            file.lock()
                .map_err(|e| format!("cannot lock the helper config: {e}"))?;
            Ok(Some(file))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot open the helper config lock: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn there_is_no_lock_before_the_helper_folder_exists() {
        let dir = tempfile::tempdir().expect("tmp");
        let env = Env::default().with_os("HOME", dir.path());
        assert!(lock_config(&env).expect("no error").is_none());
    }

    #[test]
    fn the_lock_file_is_private_and_excludes_a_second_holder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tmp");
        let env = Env::default().with_os("HOME", dir.path());
        let config_file = config::config_path(&env);
        fs::create_dir_all(config_file.parent().expect("parent")).expect("mkdir");
        let held = lock_config(&env).expect("lock").expect("a lock file");
        let mut name = config_file.into_os_string();
        name.push(".lock");
        let mode = fs::metadata(&name).expect("stat").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let second = OpenOptions::new().write(true).open(&name).expect("open");
        assert!(second.try_lock().is_err(), "a second holder must wait");
        drop(held);
        assert!(second.try_lock().is_ok(), "released with the guard");
    }
}
