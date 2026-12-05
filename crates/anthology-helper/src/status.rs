//! Which connections are marked failed, in `<ah>/helper/connections-state.json`.
//!
//! The file is `{"failed": {"<connection id>": {"reason": "<text>", "ts": <epoch seconds>}}}`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anthology_core::Env;
use anthology_pycompat::json::{Int, Map, Value};

use crate::config::helper_dir;
use crate::store;

const FAILED: &str = "failed";

fn path(env: &Env) -> PathBuf {
    helper_dir(env).join("connections-state.json")
}

/// Marks a connection failed, with the reason and the time. A second mark replaces the first.
pub fn mark_failed(env: &Env, id: &str, reason: &str, ts: i64) -> Result<(), String> {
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
        failed.insert(id.to_string(), Value::Object(mark));
        top.insert(FAILED.to_string(), Value::Object(failed));
    })
}

/// Removes a connection's failed mark. A connection with no mark is not an error.
pub fn clear(env: &Env, id: &str) -> Result<(), String> {
    store::update_json(&path(env), |root| {
        let failed = root
            .as_object_mut()
            .and_then(|top| top.get_mut(FAILED))
            .and_then(Value::as_object_mut);
        if let Some(failed) = failed {
            failed.remove(id);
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
