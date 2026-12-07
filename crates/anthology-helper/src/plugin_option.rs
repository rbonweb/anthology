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

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use anthology_core::Env;
use anthology_pycompat::json::Value;

use crate::config::{self, Connection, HelperConfig, LockError, PROVIDER_ID_RULE};
use crate::{status, store};

/// How long the session-start sync waits for another helper command that holds the config lock.
const LOCK_WAIT: Duration = Duration::from_secs(2);
/// The most characters of a bad id that an error echoes.
const ECHO_CHARS: usize = 64;

/// Where the user sets the option, as Claude Code's docs name it: `Configure options` is the
/// item on the **Installed** tab of `/plugin` for a plugin that declares `userConfig`. A change
/// is read at the next session start.
pub const WHERE_TO_SET: &str = "in Claude Code's plugin settings (/plugin, Installed tab, Anthology, Configure options; or /plugin configure anthology@anthology), then start a new session";

/// Why [`sync`] changed nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum SyncError {
    /// The option's value has a bad or repeated id.
    BadOption(String),
    /// Another helper command held the config lock for the whole wait.
    Busy,
    /// `config.json` or its lock could not be used, or the new list would make it invalid.
    Config(String),
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncError::BadOption(e) | SyncError::Config(e) => f.write_str(e),
            SyncError::Busy => f.write_str(
                "the plugin option ids were not synced: another helper command held the helper config; they sync at the next session start",
            ),
        }
    }
}

impl SyncError {
    /// The one-line note for the user, with the advice that fits the cause: only a bad option
    /// is told to fix the option.
    pub fn note(&self) -> String {
        match self {
            SyncError::BadOption(e) => {
                format!("{e}. Nothing was synced. Set the ids {WHERE_TO_SET}.")
            }
            SyncError::Config(e) => {
                format!(
                    "{e}. Nothing was synced. Fix config.json or the roles; `anthology helper setup preview` shows what is wrong."
                )
            }
            SyncError::Busy => self.to_string(),
        }
    }
}

/// A bad id as an error shows it: cut to [`ECHO_CHARS`] characters.
fn echo(id: &str) -> String {
    let mut shown: String = id.chars().take(ECHO_CHARS).collect();
    if id.chars().count() > ECHO_CHARS {
        shown.push('…');
    }
    shown
}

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
                "plugin option {OPTION_KEY}: id {:?} must be {PROVIDER_ID_RULE}",
                echo(piece)
            ));
        }
        if ids.iter().any(|i| i == piece) {
            return Err(format!(
                "plugin option {OPTION_KEY}: id {:?} is listed twice",
                echo(piece)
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

/// Makes `cfg.connections` the `ids`, in order.
pub fn apply_ids(cfg: &mut HelperConfig, ids: &[String]) {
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
    cfg.connections = keep;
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
/// An unreadable config, or one that the new list would make invalid, is an error and changes
/// nothing.
fn sync_config(env: &Env, ids: &[String]) -> Result<(), SyncError> {
    let Some(mut cfg) = config::load(env).map_err(SyncError::Config)? else {
        return Ok(());
    };
    let before = cfg.connections.clone();
    apply_ids(&mut cfg, ids);
    if cfg.connections == before {
        return Ok(());
    }
    let problems = config::validate(&cfg);
    if !problems.is_empty() {
        return Err(SyncError::Config(format!(
            "the helper config would be invalid with the plugin option ids ({})",
            problems.join("; ")
        )));
    }
    config::save(env, &cfg).map_err(SyncError::Config)
}

/// What the session-start hook does with the option: reads `CLAUDE_PLUGIN_OPTION_…` from `env`
/// and brings the helper's own files in line with it.
///
/// - Unset or empty: nothing is written, except `plugin-ids.json` is emptied when it holds ids.
/// - Set with a bad id or a repeated id: an error, and nothing is written.
/// - Set and good: `config.json` (when there is one) gets the ids as its connections, and
///   `plugin-ids.json` keeps them. The failed marks are then swept: a mark of any id that is not
///   in the list is cleared, whichever sync or job left it, so a sync that stopped half way is
///   healed by the next. Run again with the same value, it writes nothing.
/// - The config lock is waited for at most two seconds: a helper command that holds it longer
///   (a setup check call) makes the sync skip with [`SyncError::Busy`], and session start goes on.
pub fn sync(env: &Env) -> Result<(), SyncError> {
    let ids = parse_ids(env.get(OPTION_ENV).unwrap_or("")).map_err(SyncError::BadOption)?;
    if ids.is_empty() {
        // Empties the ids file only when it holds some, so an unset option on a machine that
        // never set one creates nothing.
        return write_ids(env, &[]).map_err(SyncError::Config);
    }
    // One lock around the load and the save, so a `connections enable` that runs at the same time
    // is not overwritten.
    let _lock = config::lock_within(env, LOCK_WAIT).map_err(|e| match e {
        LockError::Busy => SyncError::Busy,
        LockError::Failed(text) => SyncError::Config(text),
    })?;
    sync_config(env, &ids)?;
    write_ids(env, &ids).map_err(SyncError::Config)?;
    status::retain_only(env, &ids).map_err(SyncError::Config)
}
