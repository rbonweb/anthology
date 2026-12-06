//! The session-start check of Console Haiku: one sentence for the helper line that says whether
//! the helper's `default` role can be reached.
//!
//! The check asks the `default` role's model on each enabled Console connection, in config
//! order, with the same one-token call as `anthology helper connections check`
//! ([`http::console_check`]), and stops at the first connection that answers. It never holds a
//! session up: the whole check has a hard limit ([`LIMIT`]); past it the sentence says the check
//! did not finish and the session goes on.
//!
//! The result is kept for [`CACHE_SECS`] in `<ah>/helper/session-check.json` (mode 600): the time,
//! the model, the enabled connection ids and one status per connection asked (`ok`, an error
//! class, or `timeout`). It never holds the key or any text from a reply. A session inside that
//! time reuses the file and makes no call. The file is ignored when it is older than the limit,
//! newer than now, or made for other connections or another model.
//!
//! A pass clears a stale failed mark on that connection (as `connections check` does). A failure
//! adds no mark: the run path marks on real jobs.

use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_pycompat::json::{Int, Map, Value};

use crate::config::{self, Role, helper_dir};
use crate::failover::Failure;
use crate::http::{self, CheckResult, Endpoints};
use crate::keyfile;
use crate::pairing::Endpoint;
use crate::{setup, status, store};

/// The whole check, every call together, is cut off after this long.
pub const LIMIT: Duration = Duration::from_secs(4);
/// A result is reused for this many seconds.
pub const CACHE_SECS: i64 = 30 * 60;

const OK: &str = "ok";
const TIMEOUT: &str = "timeout";
const CLASSES: [&str; 5] = ["auth", "access", "credit", "quota", "network"];

/// The sentence for the helper line, or `None` when there is nothing to check (no enabled
/// connection, no Console `default` role, a key that cannot be read). `now` is epoch seconds.
pub fn sentence(env: &Env, now: i64) -> Option<String> {
    sentence_with(env, &setup::endpoints(env), now, LIMIT)
}

/// [`sentence`] against `ep`, with `limit` for the whole check.
pub fn sentence_with(env: &Env, ep: &Endpoints, now: i64, limit: Duration) -> Option<String> {
    let cfg = config::load(env).ok()??;
    let spec = cfg
        .roles
        .get(&Role::Default)
        .filter(|s| s.endpoint == Endpoint::Console)?;
    let ids: Vec<String> = cfg
        .connections
        .iter()
        .filter(|c| c.enabled)
        .map(|c| c.id.clone())
        .collect();
    if ids.is_empty() {
        return None;
    }
    if let Some(rows) = read_cache(env, now, &spec.model, &ids) {
        return render(&rows);
    }
    let key = Arc::new(keyfile::read_key(env, &cfg.key_file, &cfg.key_var).ok()?);
    let rows = ask(ep.clone(), key, &spec.model, &ids, limit);
    for (id, st) in &rows {
        // A mark is only looked up, so a good check leaves no state file behind.
        if st == OK && status::failed(env).contains_key(id) {
            let _ = status::clear(env, id);
        }
    }
    let _ = write_cache(env, now, &spec.model, &ids, &rows);
    render(&rows)
}

/// One status per connection asked: `ok`, a class from [`CLASSES`], or `timeout` for the call that
/// was still running at the limit. The calls run on one thread, so the limit covers all of them;
/// a call that outlives the limit is left to end with the process.
fn ask(
    ep: Endpoints,
    key: Arc<keyfile::Secret>,
    model: &str,
    ids: &[String],
    limit: Duration,
) -> Vec<(String, String)> {
    let (tx, rx) = mpsc::channel::<(String, &'static str)>();
    let (model, asked) = (model.to_string(), ids.to_vec());
    thread::spawn(move || {
        for id in asked {
            let st = class_of(&http::console_check(&ep, &key, &id, &model));
            let done = st == OK;
            if tx.send((id, st)).is_err() || done {
                break;
            }
        }
    });
    let deadline = Instant::now() + limit;
    let mut rows: Vec<(String, String)> = Vec::new();
    while rows.last().is_none_or(|(_, st)| st != OK) && rows.len() < ids.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok((id, st)) => rows.push((id, st.to_string())),
            Err(e) => {
                // At the limit the call in flight is `timeout`; a worker that died is `network`.
                let st = if e == mpsc::RecvTimeoutError::Timeout {
                    TIMEOUT
                } else {
                    "network"
                };
                rows.push((ids[rows.len()].clone(), st.to_string()));
                break;
            }
        }
    }
    rows
}

fn class_of(r: &CheckResult) -> &'static str {
    match r {
        CheckResult::Ok => OK,
        CheckResult::Failed { failure, .. } => match failure {
            Failure::Auth => "auth",
            Failure::Access => "access",
            Failure::Credit => "credit",
            Failure::Quota { .. } => "quota",
            Failure::Down => "network",
        },
    }
}

/// The sentence for a set of statuses. Reachable wins over everything; then a call that did not
/// finish; else the classes.
fn render(rows: &[(String, String)]) -> Option<String> {
    if let Some((id, _)) = rows.iter().find(|(_, st)| st == OK) {
        return Some(format!("Console Haiku is reachable ({id})."));
    }
    if rows.iter().any(|(_, st)| st == TIMEOUT) {
        return Some(format!("Console Haiku was not checked ({TIMEOUT})."));
    }
    if rows.is_empty() {
        return None;
    }
    let list: Vec<String> = rows.iter().map(|(id, st)| format!("{id}: {st}")).collect();
    Some(format!(
        "Console Haiku is not reachable ({}): send helper jobs to Go with `--role bulk`, Sonnet last.",
        list.join("; ")
    ))
}

fn cache_path(env: &Env) -> std::path::PathBuf {
    helper_dir(env).join("session-check.json")
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn write_cache(
    env: &Env,
    now: i64,
    model: &str,
    ids: &[String],
    rows: &[(String, String)],
) -> Result<(), String> {
    let mut doc = Map::new();
    doc.insert("ts".to_string(), Value::Int(Int::Small(now)));
    doc.insert("model".to_string(), text(model));
    doc.insert(
        "enabled".to_string(),
        Value::Array(ids.iter().map(|i| text(i)).collect()),
    );
    let checked = rows
        .iter()
        .map(|(id, st)| {
            let mut row = Map::new();
            row.insert("id".to_string(), text(id));
            row.insert("status".to_string(), text(st));
            Value::Object(row)
        })
        .collect();
    doc.insert("checked".to_string(), Value::Array(checked));
    store::update_json(&cache_path(env), |root| *root = Value::Object(doc))
}

/// The cached statuses when the file is younger than [`CACHE_SECS`] (and not from the future),
/// made for this model and these enabled connections, and every row names one of them with a
/// status this module writes. Anything else is `None`: the file is only a hint, never trusted.
fn read_cache(env: &Env, now: i64, model: &str, ids: &[String]) -> Option<Vec<(String, String)>> {
    let root = store::read_json(&cache_path(env));
    let doc = root.as_object()?;
    let age = now - doc.get("ts")?.as_i64()?;
    if !(0..CACHE_SECS).contains(&age) || doc.get("model")?.as_str()? != model {
        return None;
    }
    let enabled: Vec<&str> = doc
        .get("enabled")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    if enabled != ids {
        return None;
    }
    let mut rows = Vec::new();
    for row in doc.get("checked")?.as_array()? {
        let row = row.as_object()?;
        let id = row.get("id")?.as_str()?;
        let st = row.get("status")?.as_str()?;
        let known =
            ids.iter().any(|i| i == id) && (st == OK || st == TIMEOUT || CLASSES.contains(&st));
        if !known {
            return None;
        }
        rows.push((id.to_string(), st.to_string()));
    }
    Some(rows)
}
