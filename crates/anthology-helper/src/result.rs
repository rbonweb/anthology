//! What a job reports: the status, what ran, what it made and what it used, as one line of JSON.

use std::path::{Path, PathBuf};

use anthology_pycompat::json::{self, DumpOpts, Int, Map, Value};

use crate::config::{Mode, Role};
use crate::pairing::Endpoint;
use crate::store::Tokens;

/// How a job ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Failed,
    /// The provider's usage or credit is out.
    Quota,
    /// Nothing could run the job: a gate failed, or every service on the chain was down.
    Unavailable,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Done => "done",
            Status::Failed => "failed",
            Status::Quota => "quota",
            Status::Unavailable => "unavailable",
        }
    }
}

/// The exit code of the command for a status: done 0, failed 1, quota 3, unavailable 4 (a usage
/// error is 2).
pub fn exit_code(s: Status) -> i32 {
    match s {
        Status::Done => 0,
        Status::Failed => 1,
        Status::Quota => 3,
        Status::Unavailable => 4,
    }
}

/// The result of one job. `tests` is `passed`, `failed`, `stalled` or `not-run`; `cost_basis` is
/// `list` (a list-price figure) or `go-tokens` (Go reports tokens, never a cost). `out` is the file
/// a `read` job's answer was written to (`<ah>/helper/out/<run_id>.md`), `None` when none was.
#[derive(Clone, Debug, PartialEq)]
pub struct JobResult {
    pub status: Status,
    pub reason: Option<String>,
    pub engine: &'static str,
    pub role: Role,
    pub endpoint: Option<Endpoint>,
    pub model: Option<String>,
    pub connection: Option<String>,
    pub mode: Mode,
    pub worktree: Option<PathBuf>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub out: Option<PathBuf>,
    pub tests: &'static str,
    pub changed_lines: Option<u64>,
    pub attempts: u32,
    pub tokens: Tokens,
    pub cost_usd: Option<f64>,
    pub cost_basis: &'static str,
    pub resets_at: Option<String>,
    /// What the lead does on a `quota` result: `wait` or `sonnet`. `None` for every other status.
    pub on_quota: Option<&'static str>,
    pub log: Option<PathBuf>,
    pub secs: u64,
}

/// One line, with no space after `,` or `:`; keys keep the order they are inserted in.
const LINE: DumpOpts = DumpOpts {
    item_sep: ",",
    key_sep: ":",
    ..json::PY_DEFAULT
};

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn opt_text(s: &Option<String>) -> Value {
    s.as_deref().map_or(Value::Null, text)
}

fn opt_path(p: &Option<PathBuf>) -> Value {
    p.as_deref().map_or(Value::Null, path)
}

fn path(p: &Path) -> Value {
    Value::Str(p.to_string_lossy().into_owned())
}

fn int(n: u64) -> Value {
    Value::Int(Int::Small(i64::try_from(n).unwrap_or(i64::MAX)))
}

impl JobResult {
    /// The result as one line of JSON, with the keys in the order of the fields.
    pub fn to_json(&self) -> String {
        let mut tokens = Map::new();
        tokens.insert("input".to_string(), int(self.tokens.input));
        tokens.insert("cache_read".to_string(), int(self.tokens.cache_read));
        tokens.insert("cache_write".to_string(), int(self.tokens.cache_write));
        tokens.insert("output".to_string(), int(self.tokens.output));

        let mut m = Map::new();
        let mut put = |key: &str, value: Value| m.insert(key.to_string(), value);
        put("status", text(self.status.name()));
        put("reason", opt_text(&self.reason));
        put("engine", text(self.engine));
        put("role", text(self.role.name()));
        put(
            "endpoint",
            self.endpoint.map_or(Value::Null, |e| text(e.name())),
        );
        put("model", opt_text(&self.model));
        put("connection", opt_text(&self.connection));
        put("mode", text(self.mode.name()));
        put("worktree", opt_path(&self.worktree));
        put("branch", opt_text(&self.branch));
        put("commit", opt_text(&self.commit));
        put("out", opt_path(&self.out));
        put("tests", text(self.tests));
        put("changed_lines", self.changed_lines.map_or(Value::Null, int));
        put("attempts", int(u64::from(self.attempts)));
        put("tokens", Value::Object(tokens));
        put(
            "cost_usd",
            self.cost_usd
                .filter(|c| c.is_finite())
                .map_or(Value::Null, Value::Float),
        );
        put("cost_basis", text(self.cost_basis));
        put("resets_at", opt_text(&self.resets_at));
        put("on_quota", self.on_quota.map_or(Value::Null, text));
        put("log", opt_path(&self.log));
        put("secs", int(self.secs));
        json::dumps(&Value::Object(m), &LINE)
    }
}
