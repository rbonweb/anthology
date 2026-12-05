//! The helper's ready check for session start: a valid config and a usable key file. It only
//! reads files; it never spawns a process and never puts the key's value in the result.

use anthology_core::Env;

use crate::{config, keyfile};

/// True when the config loads, [`config::validate`] finds nothing wrong and the key file it names
/// passes [`keyfile::check_key_file`]. Any failure, including a file that cannot be read, is
/// `false`.
pub fn config_ready(env: &Env) -> bool {
    let Ok(Some(cfg)) = config::load(env) else {
        return false;
    };
    config::validate(&cfg).is_empty()
        && keyfile::check_key_file(env, &cfg.key_file, &cfg.key_var).is_ok()
}
