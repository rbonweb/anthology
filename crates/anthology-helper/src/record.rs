//! The helper's record of finished jobs, in `<ah>/helper/record.json`: at most [`KEEP`] per model
//! and mode, the last [`KEEP`] runs that ran the model first (see [`ran_model`]); what room is
//! left goes to the newest jobs that did not run it. The pass bars and the offers read it.
//!
//! The file is `{"entries": [<entry>, ...]}`, oldest first. An entry that does not parse is
//! dropped the next time the file is written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anthology_core::Env;
use anthology_pycompat::json::{Int, Map, Value};
use sha2::{Digest, Sha256};

use crate::config::{Mode, helper_dir};
use crate::result::Status;
use crate::store;
pub use crate::store::Tokens;

/// Entries kept per `(model, mode)`.
pub const KEEP: usize = 50;

const ENTRIES: &str = "entries";

/// How a job ended, for the pass bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    FirstRun,
    AfterRetry,
    Failed,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::FirstRun => "first_run",
            Outcome::AfterRetry => "after_retry",
            Outcome::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<Outcome> {
        match s {
            "first_run" => Some(Outcome::FirstRun),
            "after_retry" => Some(Outcome::AfterRetry),
            "failed" => Some(Outcome::Failed),
            _ => None,
        }
    }
}

/// One finished job.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub ts: i64,
    pub engine: String,
    pub model: String,
    pub mode: Mode,
    pub repo: String,
    pub outcome: Outcome,
    pub status: String,
    pub tokens: Tokens,
    pub secs: u64,
    pub cost_usd: Option<f64>,
    pub connection: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
}

fn path(env: &Env) -> PathBuf {
    helper_dir(env).join("record.json")
}

fn int(n: u64) -> Value {
    Value::Int(Int::Small(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn text_or_null(s: &Option<String>) -> Value {
    s.as_ref().map_or(Value::Null, |s| Value::Str(s.clone()))
}

fn to_value(e: &Entry) -> Value {
    let mut tokens = Map::new();
    tokens.insert("input".to_string(), int(e.tokens.input));
    tokens.insert("cache_read".to_string(), int(e.tokens.cache_read));
    tokens.insert("cache_write".to_string(), int(e.tokens.cache_write));
    tokens.insert("output".to_string(), int(e.tokens.output));
    let mut m = Map::new();
    m.insert("ts".to_string(), Value::Int(Int::Small(e.ts)));
    m.insert("engine".to_string(), Value::Str(e.engine.clone()));
    m.insert("model".to_string(), Value::Str(e.model.clone()));
    m.insert("mode".to_string(), Value::Str(e.mode.name().to_string()));
    m.insert("repo".to_string(), Value::Str(e.repo.clone()));
    m.insert(
        "outcome".to_string(),
        Value::Str(e.outcome.name().to_string()),
    );
    m.insert("status".to_string(), Value::Str(e.status.clone()));
    m.insert("tokens".to_string(), Value::Object(tokens));
    m.insert("secs".to_string(), int(e.secs));
    m.insert(
        "cost_usd".to_string(),
        e.cost_usd.map_or(Value::Null, Value::Float),
    );
    m.insert("connection".to_string(), text_or_null(&e.connection));
    m.insert("branch".to_string(), text_or_null(&e.branch));
    m.insert("commit".to_string(), text_or_null(&e.commit));
    Value::Object(m)
}

fn count(m: &Map, key: &str) -> Option<u64> {
    m.get(key)
        .and_then(Value::as_i64)
        .and_then(|n| u64::try_from(n).ok())
}

fn text(m: &Map, key: &str) -> Option<String> {
    m.get(key).and_then(Value::as_str).map(str::to_string)
}

fn from_value(v: &Value) -> Option<Entry> {
    let m = v.as_object()?;
    let t = m.get("tokens")?.as_object()?;
    let cost_usd = match m.get("cost_usd") {
        Some(Value::Float(f)) => Some(*f),
        Some(Value::Int(Int::Small(i))) => Some(*i as f64),
        _ => None,
    };
    Some(Entry {
        ts: m.get("ts")?.as_i64()?,
        engine: text(m, "engine")?,
        model: text(m, "model")?,
        mode: Mode::parse(&text(m, "mode")?)?,
        repo: text(m, "repo")?,
        outcome: Outcome::parse(&text(m, "outcome")?)?,
        status: text(m, "status")?,
        tokens: Tokens {
            input: count(t, "input")?,
            cache_read: count(t, "cache_read")?,
            cache_write: count(t, "cache_write")?,
            output: count(t, "output")?,
        },
        secs: count(m, "secs")?,
        cost_usd,
        connection: text(m, "connection"),
        branch: text(m, "branch"),
        commit: text(m, "commit"),
    })
}

fn entries_of(root: &Value) -> Vec<Entry> {
    root.as_object()
        .and_then(|m| m.get(ENTRIES))
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(from_value).collect())
        .unwrap_or_default()
}

/// Whether the job ran the model: its status is `done` or `failed`. A `quota` or `unavailable`
/// job started an engine but never reached the model, so it says nothing of the model's quality.
pub fn ran_model(e: &Entry) -> bool {
    e.status == Status::Done.name() || e.status == Status::Failed.name()
}

/// Per `(model, mode)`, keeps the newest [`KEEP`] entries that ran the model, then fills what is
/// left of [`KEEP`] with the newest others; the order is kept. A week on quota thus never pushes
/// the real runs out.
fn trim(entries: Vec<Entry>) -> Vec<Entry> {
    let mut groups: HashMap<(String, Mode), (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        let (ran, other) = groups.entry((e.model.clone(), e.mode)).or_default();
        let list = if ran_model(e) { ran } else { other };
        list.push(i);
    }
    let mut keep = vec![false; entries.len()];
    for (ran, other) in groups.values() {
        let ran = &ran[ran.len().saturating_sub(KEEP)..];
        let room = KEEP - ran.len();
        let other = &other[other.len().saturating_sub(room)..];
        for &i in ran.iter().chain(other) {
            keep[i] = true;
        }
    }
    entries
        .into_iter()
        .zip(keep)
        .filter_map(|(e, k)| k.then_some(e))
        .collect()
}

/// Adds an entry, then trims the record (see [`trim`]), under the store's lock.
pub fn append(env: &Env, e: &Entry) -> Result<(), String> {
    store::update_json(&path(env), |root| {
        let mut entries = entries_of(root);
        entries.push(e.clone());
        let list = trim(entries).iter().map(to_value).collect();
        if let Some(top) = root.as_object_mut() {
            top.insert(ENTRIES.to_string(), Value::Array(list));
        }
    })
}

/// Every entry in the record, oldest first. A missing or damaged file gives none.
pub fn load(env: &Env) -> Vec<Entry> {
    entries_of(&store::read_json(&path(env)))
}

/// The first 16 hex characters of the sha256 of the canonical path: names a repo in the record
/// without storing where it is. A path that cannot be resolved is hashed as given.
pub fn repo_hash(root: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let digest = Sha256::digest(canonical.as_os_str().as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}
