//! The Console provider ids as a plugin option of the Anthology plugin.
//!
//! The user sets `console_provider_ids` in Claude Code's own plugin settings (the `userConfig`
//! field in the plugin's `plugin.json`): a comma-separated list, in failover order. Claude Code
//! keeps the value in its `settings.json` under `pluginConfigs`, and hands it to the plugin's
//! hook processes in `CLAUDE_PLUGIN_OPTION_CONSOLE_PROVIDER_IDS`. A plain Bash command does not
//! get it, so the session-start hook calls [`sync`], which copies the ids into the helper's own
//! files. Nothing here reads or writes the user's Claude Code settings.
//!
//! Two files are written, both under `<ah>/helper/`:
//! - `plugin-ids.json`, `{"ids": [...]}`: the ids last synced. While it is not empty, the option
//!   controls the connection list ([`controls_list`]). It is kept even when there is no
//!   `config.json` yet, so that setup can use the ids.
//! - `config.json`: its `connections` become the ids, in the option's order. A connection that
//!   stays keeps its label and enabled flag; a new one gets the id as its label and is enabled.
//!
//! An unset option writes nothing, except that it empties `plugin-ids.json` when that holds ids.
//! The connection list is then left as it was last synced, and `connections add|remove|move`
//! work again.

use std::path::PathBuf;

use anthology_core::Env;
use anthology_pycompat::json::Value;

use crate::config::{self, Connection, HelperConfig, PROVIDER_ID_RULE};
use crate::{status, store};

/// The option's name in the plugin manifest's `userConfig`.
pub const OPTION_KEY: &str = "console_provider_ids";
/// The variable Claude Code exports to the plugin's hook processes: `CLAUDE_PLUGIN_OPTION_` and
/// the option name in capitals.
pub const OPTION_ENV: &str = "CLAUDE_PLUGIN_OPTION_CONSOLE_PROVIDER_IDS";

const IDS: &str = "ids";

fn store_path(env: &Env) -> PathBuf {
    config::helper_dir(env).join("plugin-ids.json")
}

/// The ids in the option's value: split on commas, trimmed, empty pieces skipped. Each id must
/// pass the rule `connections add` uses, and none may repeat. The error is one line that names
/// the option and the first id that fails.
pub fn parse_ids(raw: &str) -> Result<Vec<String>, String> {
    let mut ids: Vec<String> = Vec::new();
    for piece in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if !config::valid_provider_id(piece) {
            return Err(format!(
                "plugin option {OPTION_KEY}: id {piece:?} must be {PROVIDER_ID_RULE}"
            ));
        }
        if ids.iter().any(|i| i == piece) {
            return Err(format!(
                "plugin option {OPTION_KEY}: id {piece:?} is listed twice"
            ));
        }
        ids.push(piece.to_string());
    }
    Ok(ids)
}

/// The ids last synced; empty when the option is not controlling the list.
pub fn stored(env: &Env) -> Vec<String> {
    store::read_json(&store_path(env))
        .as_object()
        .and_then(|m| m.get(IDS))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// True while the plugin option holds ids: the connection list is then the option's, not the
/// user's to add to, remove from or reorder here.
pub fn controls_list(env: &Env) -> bool {
    !stored(env).is_empty()
}

/// Makes `cfg.connections` the `ids`, in order. Returns the ids the list lost.
pub fn apply_ids(cfg: &mut HelperConfig, ids: &[String]) -> Vec<String> {
    let old = std::mem::take(&mut cfg.connections);
    let mut keep: Vec<Connection> = Vec::new();
    for id in ids {
        keep.push(
            old.iter()
                .find(|c| &c.id == id)
                .cloned()
                .unwrap_or_else(|| Connection {
                    id: id.clone(),
                    label: id.clone(),
                    enabled: true,
                }),
        );
    }
    let dropped = old
        .into_iter()
        .filter(|c| !ids.contains(&c.id))
        .map(|c| c.id)
        .collect();
    cfg.connections = keep;
    dropped
}

fn write_ids(env: &Env, ids: &[String]) -> Result<(), String> {
    if stored(env) == ids {
        return Ok(());
    }
    store::update_json(&store_path(env), |root| {
        if let Some(top) = root.as_object_mut() {
            let list = ids.iter().map(|i| Value::Str(i.clone())).collect();
            top.insert(IDS.to_string(), Value::Array(list));
        }
    })
}

/// Copies the ids into `config.json`, when there is one. Writes only when the list changes.
/// Returns the ids the list lost. An unreadable config, or one that the new list would make
/// invalid, is an error and changes nothing.
fn sync_config(env: &Env, ids: &[String]) -> Result<Vec<String>, String> {
    let Some(mut cfg) = config::load(env)? else {
        return Ok(Vec::new());
    };
    let before = cfg.connections.clone();
    let dropped = apply_ids(&mut cfg, ids);
    if cfg.connections == before {
        return Ok(Vec::new());
    }
    let problems = config::validate(&cfg);
    if !problems.is_empty() {
        return Err(format!(
            "plugin option {OPTION_KEY}: the helper config would be invalid ({}); nothing changed",
            problems.join("; ")
        ));
    }
    config::save(env, &cfg)?;
    Ok(dropped)
}

/// What the session-start hook does with the option: reads `CLAUDE_PLUGIN_OPTION_…` from `env`
/// and brings the helper's own files in line with it.
///
/// - Unset or empty: nothing is written, except `plugin-ids.json` is emptied when it holds ids.
/// - Set with a bad id or a repeated id: an error, and nothing is written.
/// - Set and good: `config.json` (when there is one) gets the ids as its connections, and
///   `plugin-ids.json` keeps them. A failed mark of a connection the list lost is cleared, as
///   `connections remove` does. Run again with the same value, it writes nothing.
pub fn sync(env: &Env) -> Result<(), String> {
    let ids = parse_ids(env.get(OPTION_ENV).unwrap_or(""))?;
    if ids.is_empty() {
        // Empties the ids file only when it holds some, so an unset option on a machine that
        // never set one creates nothing.
        return write_ids(env, &[]);
    }
    // One lock around the load and the save, so a `connections enable` that runs at the same time
    // is not overwritten.
    let _lock = config::lock(env)?;
    let dropped = sync_config(env, &ids)?;
    write_ids(env, &ids)?;
    for id in dropped {
        status::clear(env, &id)?;
    }
    Ok(())
}
