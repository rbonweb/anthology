//! Which connections are marked failed, in `<ah>/helper/connections-state.json`.
//!
//! The file is `{"failed": {"<connection id>": {"reason": "<text>", "ts": <epoch seconds>}}}`. A
//! mark of a quota that named its reset time also holds `"until": <epoch seconds>`: it expires
//! once that time has passed ([`clear_expired`]). Every other mark stays until the user clears it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use anthology_core::Env;
use anthology_pycompat::json::{Int, Map, Value};

use crate::config::helper_dir;
use crate::store;

const FAILED: &str = "failed";
const UNTIL: &str = "until";

fn path(env: &Env) -> PathBuf {
    helper_dir(env).join("connections-state.json")
}

/// Marks a connection failed, with the reason and the time. A second mark replaces the first.
/// The mark stays until it is cleared.
pub fn mark_failed(env: &Env, id: &str, reason: &str, ts: i64) -> Result<(), String> {
    mark_failed_until(env, id, reason, ts, None)
}

/// Like [`mark_failed`], and the mark expires when the clock reaches `until` (epoch seconds);
/// `None` is a mark with no end.
pub fn mark_failed_until(
    env: &Env,
    id: &str,
    reason: &str,
    ts: i64,
    until: Option<i64>,
) -> Result<(), String> {
    store::update_json(&path(env), |root| {
        let Some(top) = root.as_object_mut() else {
            return;
        };
        let mut failed = top
            .remove(FAILED)
            .and_then(Value::into_object)
            .unwrap_or_else(Map::new);
        let mut mark = Map::new();
        mark.insert("reason".to_string(), Value::Str(reason.to_string()));
        mark.insert("ts".to_string(), Value::Int(Int::Small(ts)));
        if let Some(until) = until {
            mark.insert(UNTIL.to_string(), Value::Int(Int::Small(until)));
        }
        failed.insert(id.to_string(), Value::Object(mark));
        top.insert(FAILED.to_string(), Value::Object(failed));
    })
}

/// The time a mark expires at, when it has one.
fn until_of(mark: &Value) -> Option<i64> {
    mark.as_object()
        .and_then(|m| m.get(UNTIL))
        .and_then(Value::as_i64)
}

/// Removes every mark whose reset time is `now` or earlier. A mark with no reset time stays. The
/// file is not touched when nothing has expired.
pub fn clear_expired(env: &Env, now: i64) -> Result<(), String> {
    let expired = |mark: &Value| until_of(mark).is_some_and(|until| until <= now);
    let any = store::read_json(&path(env))
        .as_object()
        .and_then(|top| top.get(FAILED))
        .and_then(Value::as_object)
        .is_some_and(|marks| marks.iter().any(|(_, mark)| expired(mark)));
    if !any {
        return Ok(());
    }
    store::update_json(&path(env), |root| {
        let failed = root
            .as_object_mut()
            .and_then(|top| top.get_mut(FAILED))
            .and_then(Value::as_object_mut);
        if let Some(failed) = failed {
            let ids: Vec<String> = failed
                .iter()
                .filter(|(_, mark)| expired(mark))
                .map(|(id, _)| id.to_string())
                .collect();
            for id in ids {
                failed.remove(&id);
            }
        }
    })
}

/// Removes a connection's failed mark. A connection with no mark is not an error.
pub fn clear(env: &Env, id: &str) -> Result<(), String> {
    store::update_json(&path(env), |root| remove_mark(root, id))
}

/// [`clear`] that waits at most `wait` for the store's lock, and gives an error when it stays
/// busy. For a caller that must not be held up.
pub fn clear_within(env: &Env, id: &str, wait: Duration) -> Result<(), String> {
    store::update_json_within(&path(env), wait, |root| remove_mark(root, id))
}

fn remove_mark(root: &mut Value, id: &str) {
    let failed = root
        .as_object_mut()
        .and_then(|top| top.get_mut(FAILED))
        .and_then(Value::as_object_mut);
    if let Some(failed) = failed {
        failed.remove(id);
    }
}

/// Removes the failed mark of every connection that is not in `keep`. The file is not touched
/// when there is no such mark.
pub fn retain_only(env: &Env, keep: &[String]) -> Result<(), String> {
    let stale = |id: &String| !keep.contains(id);
    let any = store::read_json(&path(env))
        .as_object()
        .and_then(|top| top.get(FAILED))
        .and_then(Value::as_object)
        .is_some_and(|marks| marks.iter().any(|(id, _)| stale(&id.to_string())));
    if !any {
        return Ok(());
    }
    store::update_json(&path(env), |root| {
        let failed = root
            .as_object_mut()
            .and_then(|top| top.get_mut(FAILED))
            .and_then(Value::as_object_mut);
        if let Some(failed) = failed {
            let ids: Vec<String> = failed
                .iter()
                .map(|(id, _)| id.to_string())
                .filter(stale)
                .collect();
            for id in ids {
                failed.remove(&id);
            }
        }
    })
}

/// The failed connections: id to `(reason, ts)`.
pub fn failed(env: &Env) -> BTreeMap<String, (String, i64)> {
    let root = store::read_json(&path(env));
    let marks = root
        .as_object()
        .and_then(|top| top.get(FAILED))
        .and_then(Value::as_object);
    let mut out = BTreeMap::new();
    for (id, mark) in marks.into_iter().flat_map(Map::iter) {
        let reason = mark
            .as_object()
            .and_then(|m| m.get("reason"))
            .and_then(Value::as_str);
        let ts = mark
            .as_object()
            .and_then(|m| m.get("ts"))
            .and_then(Value::as_i64);
        if let (Some(reason), Some(ts)) = (reason, ts) {
            out.insert(id.to_string(), (reason.to_string(), ts));
        }
    }
    out
}
