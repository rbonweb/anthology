//! The helper's ready check for session start: a valid config and a usable key file. It only
//! reads files; it never spawns a process and never reads the key's value into the result.

use anthology_core::Env;

use crate::config;

/// True when the config loads, [`config::validate`] finds nothing wrong and the key file it names
/// passes the key file check. Any failure, including a file that cannot be read, is `false`.
pub fn config_ready(env: &Env) -> bool {
    let Ok(Some(cfg)) = config::load(env) else {
        return false;
    };
    config::validate(&cfg).is_empty() && check_key_file(env, &cfg.key_file, &cfg.key_var).is_ok()
}

// SWAP(Task 10): replace this stand-in with `crate::keyfile::check_key_file(env, file, var)`,
// whose result is `Result<KeyFileInfo, KeyFileError>`, then delete this function.
/// The key file `<home>/.config/anthology-helper/<file>` is a regular file, not a link, readable
/// by its owner only, and holds a non-empty `var` (the line rule of Task 10: a trailing `\r` and a
/// leading `export` are stripped, the first `VAR=` line wins, one pair of matching quotes goes).
fn check_key_file(env: &Env, file: &str, var: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    if file.is_empty() || file.contains('/') || file.contains("..") {
        return Err("bad file name".to_string());
    }
    let path = anthology_core::paths::home(env)
        .join(".config/anthology-helper")
        .join(file);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err("not a regular file".to_string());
    }
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("mode too open".to_string());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let prefix = format!("{var}=");
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = match line.strip_prefix("export") {
            Some(rest) if rest.starts_with(' ') => rest.trim_start_matches(' '),
            _ => line,
        };
        if let Some(value) = line.strip_prefix(&prefix) {
            let value = ['"', '\'']
                .iter()
                .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
                .unwrap_or(value);
            return if value.is_empty() {
                Err("variable is empty".to_string())
            } else {
                Ok(())
            };
        }
    }
    Err("variable missing".to_string())
}
