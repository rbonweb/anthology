//! The session-start check of the default role's model on Console: one sentence for the helper
//! line that says whether it can be reached.
//!
//! The check asks the `default` role's model on each enabled Console connection, in config
//! order, with the same one-token call as `anthology helper connections check`
//! ([`http::console_probe`]), and stops at the first connection that answers. It never holds a
//! session up: the whole check has a hard limit ([`LIMIT`]); past it the sentence says the check
//! did not finish and the session goes on.
//!
//! There are three outcomes. Only a refusal that the key or the account caused (a 401, a 403 or
//! 429 with the Console's own error body, a 402 or a credit message) says "not reachable" and
//! points to Go. A call that got no reply (offline, DNS, TLS, a proxy, the limit) and any other
//! reply (a 5xx, a 404, a 400, a page from a proxy) say "not checked" and give no advice, because
//! they say nothing about the key or the account.
//!
//! The result is kept in `<ah>/helper/session-check.json` (mode 600): the time, the model, the
//! enabled connection ids, the key file's name, its variable and its modification time (a stat; the
//! key is not read for it), and one status per connection asked. It never holds the key or any text
//! from a reply. A result lives [`CACHE_SECS`], and a "not checked" result [`UNCHECKED_SECS`]. The
//! file is ignored when it is older than that, newer than now, or made for other connections, model
//! or key. `anthology helper connections check` and `setup apply` delete it ([`clear_cache`]).
//! Its writes, and the clearing of a mark, wait at most [`LOCK_WAIT`] for a lock and skip on
//! contention.
//!
//! A pass clears a stale failed mark on that connection (as `connections check` does). A failure
//! adds no mark: the run path marks on real jobs.

use std::fs;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use anthology_core::Env;
use anthology_pycompat::json::{Int, Map, Value};

use crate::config::{self, Role, helper_dir};
use crate::http::{self, Endpoints, Probe};
use crate::keyfile;
use crate::pairing::Endpoint;
use crate::{setup, status, store};

/// The whole check, every call together, is cut off after this long.
pub const LIMIT: Duration = Duration::from_secs(4);
/// A reachable or not reachable result is reused for this many seconds.
pub const CACHE_SECS: i64 = 30 * 60;
/// A result with any "not checked" in it is reused for this many seconds.
pub const UNCHECKED_SECS: i64 = 2 * 60;
/// The longest a write of the cache, or the clearing of a mark, waits for a lock held elsewhere.
pub const LOCK_WAIT: Duration = Duration::from_millis(250);

const OK: &str = "ok";
const TIMEOUT: &str = "timeout";
const NETWORK: &str = "network";
/// The classes of a refusal that the key or the account caused.
const REFUSED: [&str; 4] = ["auth", "access", "credit", "quota"];
const REPLY: &str = "reply-";

/// The sentence for the helper line, or `None` when there is nothing to check or to say (no
/// enabled connection, no Console `default` role, a key that cannot be read, no room to start a
/// thread). `now` is epoch seconds.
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
    let key_mtime = fs::metadata(keyfile::key_dir(env).join(&cfg.key_file))
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_nanos()).unwrap_or(i64::MAX));
    let made_for = MadeFor {
        model: spec.model.clone(),
        ids: ids.clone(),
        key_file: cfg.key_file.clone(),
        key_var: cfg.key_var.clone(),
        key_mtime,
    };
    if let Some(rows) = read_cache(env, now, &made_for) {
        return render(&spec.model, &rows);
    }
    let key = Arc::new(keyfile::read_key(env, &cfg.key_file, &cfg.key_var).ok()?);
    let rows = ask(ep.clone(), key, &spec.model, &ids, limit)?;
    for (id, st) in &rows {
        // A mark is only looked up, so a good check leaves no state file behind.
        if st == OK && status::failed(env).contains_key(id) {
            let _ = status::clear_within(env, id, LOCK_WAIT);
        }
    }
    let _ = write_cache(env, now, &made_for, &rows);
    render(&spec.model, &rows)
}

/// Deletes the cache, so the next session start asks again. A missing file is not an error, and a
/// link in its place is removed, not followed.
pub fn clear_cache(env: &Env) {
    let _ = fs::remove_file(cache_path(env));
}

/// One status per connection asked: `ok`, a class (a refusal from [`REFUSED`], `network`, or
/// `reply-<code>`), or `timeout` for the call that was still running at the limit. The calls run
/// on one thread, so the limit covers all of them; a call that outlives the limit is left to end
/// with the process. `None` when the thread cannot be started.
fn ask(
    ep: Endpoints,
    key: Arc<keyfile::Secret>,
    model: &str,
    ids: &[String],
    limit: Duration,
) -> Option<Vec<(String, String)>> {
    let (tx, rx) = mpsc::channel::<(String, String)>();
    let (model, asked) = (model.to_string(), ids.to_vec());
    thread::Builder::new()
        .name("helper-session-check".to_string())
        .spawn(move || {
            for id in asked {
                let st = class_of(&http::console_probe(&ep, &key, &id, &model));
                let done = st == OK;
                if tx.send((id, st)).is_err() || done {
                    break;
                }
            }
        })
        .ok()?;
    let deadline = Instant::now() + limit;
    let mut rows: Vec<(String, String)> = Vec::new();
    while rows.last().is_none_or(|(_, st)| st != OK) && rows.len() < ids.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(row) => rows.push(row),
            Err(e) => {
                // At the limit the call in flight is `timeout`; a worker that died is `network`.
                let st = if e == mpsc::RecvTimeoutError::Timeout {
                    TIMEOUT
                } else {
                    NETWORK
                };
                rows.push((ids[rows.len()].clone(), st.to_string()));
                break;
            }
        }
    }
    Some(rows)
}

/// The class of one call. A refusal counts only when the key or the account caused it: a 401, a
/// 403 or 429 that carries the Console's own error body, a 402, or a credit message in that body.
/// Any other reply is `reply-<code>`, and no reply at all is `network`.
fn class_of(p: &Probe) -> String {
    use crate::failover::Failure;
    match p {
        Probe::Ok => OK.to_string(),
        Probe::Transport { .. } => NETWORK.to_string(),
        Probe::Reply {
            status,
            failure,
            own_error,
            ..
        } => match failure {
            Failure::Auth if *status == 401 => "auth",
            Failure::Credit if *status == 402 || *own_error => "credit",
            Failure::Access if *status == 403 && *own_error => "access",
            Failure::Quota { .. } if *status == 429 && *own_error => "quota",
            _ => return format!("{REPLY}{status}"),
        }
        .to_string(),
    }
}

/// How a status reads in a sentence: `reply-500` is `reply 500`.
fn show(st: &str) -> String {
    match st.strip_prefix(REPLY) {
        Some(code) => format!("reply {code}"),
        None => st.to_string(),
    }
}

/// The sentence for a set of statuses. Reachable wins over everything. When every call was
/// refused by the key or the account, it is not reachable, with the way around. Otherwise the
/// check did not finish, and the sentence says why, with no advice.
fn render(model: &str, rows: &[(String, String)]) -> Option<String> {
    if let Some((id, _)) = rows.iter().find(|(_, st)| st == OK) {
        return Some(format!("Console {model} is reachable ({id})."));
    }
    if rows.is_empty() {
        return None;
    }
    let list = |rows: &[(String, String)]| {
        rows.iter()
            .map(|(id, st)| format!("{id}: {}", show(st)))
            .collect::<Vec<_>>()
            .join("; ")
    };
    if rows.iter().all(|(_, st)| REFUSED.contains(&st.as_str())) {
        return Some(format!(
            "Console {model} is not reachable ({}): send helper jobs to Go with `--role bulk`, Sonnet last.",
            list(rows)
        ));
    }
    let why = match rows {
        [(_, st)] => show(st),
        _ => list(rows),
    };
    Some(format!("Console {model} was not checked ({why})."))
}

/// How long a set of statuses is reused: a pass or a set of refusals for [`CACHE_SECS`]. Any
/// "not checked" with no pass is only a hint about the network, so it goes stale sooner.
fn life(rows: &[(String, String)]) -> i64 {
    let reachable = rows.iter().any(|(_, st)| st == OK);
    let refused = rows.iter().all(|(_, st)| REFUSED.contains(&st.as_str()));
    if reachable || refused {
        CACHE_SECS
    } else {
        UNCHECKED_SECS
    }
}

/// A status this module writes: `ok`, a refusal class, `network`, `timeout` or `reply-<code>`.
fn known_status(st: &str) -> bool {
    st == OK
        || st == NETWORK
        || st == TIMEOUT
        || REFUSED.contains(&st)
        || st.strip_prefix(REPLY).is_some_and(|code| {
            code.len() == 3 && code.parse::<u16>().is_ok_and(|c| (100..600).contains(&c))
        })
}

/// What a cache was made for. Any difference makes it stale.
struct MadeFor {
    model: String,
    ids: Vec<String>,
    key_file: String,
    key_var: String,
    key_mtime: i64,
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
    made_for: &MadeFor,
    rows: &[(String, String)],
) -> Result<(), String> {
    let mut doc = Map::new();
    doc.insert("ts".to_string(), Value::Int(Int::Small(now)));
    doc.insert("model".to_string(), text(&made_for.model));
    doc.insert(
        "enabled".to_string(),
        Value::Array(made_for.ids.iter().map(|i| text(i)).collect()),
    );
    doc.insert("key_file".to_string(), text(&made_for.key_file));
    doc.insert("key_var".to_string(), text(&made_for.key_var));
    doc.insert(
        "key_mtime".to_string(),
        Value::Int(Int::Small(made_for.key_mtime)),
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
    store::update_json_within(&cache_path(env), LOCK_WAIT, |root| {
        *root = Value::Object(doc);
    })
}

/// The cached statuses when the file is younger than [`life`] of them (and not from the future),
/// and was made for `made_for`, and every row names one of its connections with a status this
/// module writes. Anything else is `None`: the file is only a hint, never trusted.
fn read_cache(env: &Env, now: i64, made_for: &MadeFor) -> Option<Vec<(String, String)>> {
    let root = store::read_json(&cache_path(env));
    let doc = root.as_object()?;
    let age = now - doc.get("ts")?.as_i64()?;
    let same_text = |key: &str, want: &str| doc.get(key).and_then(Value::as_str) == Some(want);
    if age < 0
        || !same_text("model", &made_for.model)
        || !same_text("key_file", &made_for.key_file)
        || !same_text("key_var", &made_for.key_var)
        || doc.get("key_mtime")?.as_i64()? != made_for.key_mtime
    {
        return None;
    }
    let enabled: Vec<&str> = doc
        .get("enabled")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    if enabled != made_for.ids {
        return None;
    }
    let mut rows = Vec::new();
    for row in doc.get("checked")?.as_array()? {
        let row = row.as_object()?;
        let id = row.get("id")?.as_str()?;
        let st = row.get("status")?.as_str()?;
        if !made_for.ids.iter().any(|i| i == id) || !known_status(st) {
            return None;
        }
        rows.push((id.to_string(), st.to_string()));
    }
    (age < life(&rows)).then_some(rows)
}
