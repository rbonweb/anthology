//! What each connection spent per month, in `<ah>/helper/spend.json`. For reporting only: it
//! never stops a run.
//!
//! The file is `{"<connection>": {"<YYYY-MM>": <usd>}}`.

use std::path::PathBuf;

use anthology_core::{Env, clock};
use anthology_pycompat::json::{Int, Map, Value};

use crate::config::helper_dir;
use crate::store;

fn path(env: &Env) -> PathBuf {
    helper_dir(env).join("spend.json")
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(Int::Small(i)) => Some(*i as f64),
        _ => None,
    }
}

/// Adds `usd` to what `connection` spent in `month`, under the store's lock. An amount that is
/// not finite or is below zero is an error and changes nothing.
pub fn add(env: &Env, connection: &str, month: &str, usd: f64) -> Result<(), String> {
    if !usd.is_finite() || usd < 0.0 {
        return Err(format!(
            "cannot add {usd} usd to the spend of {connection}: the amount must be a finite number of at least 0"
        ));
    }
    store::update_json(&path(env), |root| {
        let Some(top) = root.as_object_mut() else {
            return;
        };
        let mut months = top
            .remove(connection)
            .and_then(Value::into_object)
            .unwrap_or_else(Map::new);
        let so_far = months.get(month).and_then(number).unwrap_or(0.0);
        months.insert(month.to_string(), Value::Float(so_far + usd));
        top.insert(connection.to_string(), Value::Object(months));
    })
}

/// The UTC month of an epoch second, as `YYYY-MM`.
pub fn month_of(epoch: i64) -> String {
    let date = clock::utc_date(epoch);
    format!("{:04}-{:02}", date.y, date.m)
}

/// Every `(connection, month, usd)` in the store, ordered by connection and then month.
pub fn totals(env: &Env) -> Vec<(String, String, f64)> {
    let root = store::read_json(&path(env));
    let mut out = Vec::new();
    for (connection, months) in root.as_object().into_iter().flat_map(Map::iter) {
        for (month, usd) in months.as_object().into_iter().flat_map(Map::iter) {
            if let Some(usd) = number(usd) {
                out.push((connection.to_string(), month.to_string(), usd));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    out
}
