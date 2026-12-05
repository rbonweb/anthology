//! The OpenCode HTTP calls (Task 18): the per-connection check call, the provider-id listing and
//! the Go usage read.
//!
//! Every call carries the OpenCode key, so nothing here prints it: errors and `detail` text have
//! the key value replaced by `[redacted]` before they leave this module.

use std::fmt;
use std::time::Duration;

use anthology_pycompat::json::{self, Int, Map, Value};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::pairing::CONSOLE_URL;

/// The Go usage read (measured: `GET` with the OpenCode key as a bearer token).
pub const GO_USAGE_URL: &str = "https://opencode.ai/inference/go/v1/usage";

const USER_AGENT: &str = "anthology-helper";
/// Every call is cut off after this long. The check call asks a model for one token.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// The most characters of a server's reply that [`CheckResult::Failed`] keeps.
const DETAIL_CHARS: usize = 200;
const REDACTED: &str = "[redacted]";

/// The OpenCode URLs. [`Default`] holds the real ones; tests point both at the test server.
#[derive(Clone, Debug)]
pub struct Endpoints {
    /// The Console base URL: `/v1/messages` hangs off it.
    pub console: String,
    /// The full URL of the Go usage read.
    pub go_usage: String,
}

impl Default for Endpoints {
    fn default() -> Endpoints {
        Endpoints {
            console: CONSOLE_URL.to_string(),
            go_usage: GO_USAGE_URL.to_string(),
        }
    }
}

/// The outcome of [`console_check`].
#[derive(Clone, Debug)]
pub enum CheckResult {
    Ok,
    Failed { failure: Failure, detail: String },
}

/// The Go usage, as percent of each window used.
#[derive(Clone, Debug, PartialEq)]
pub struct GoUsage {
    pub rolling_pct: Option<f64>,
    pub weekly_pct: Option<f64>,
    pub monthly_pct: Option<f64>,
}

/// A reply: its status and its body text.
struct Reply {
    status: u16,
    body: String,
}

/// One agent per call: TLS through the OS trust store (as the installer's fetch does), no
/// redirects (a redirect must never carry the key to another host), and no proxy (the helper
/// holds no `Env` here, and only `anthology-cli` reads the process environment).
fn agent() -> Agent {
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Agent::config_builder()
        .tls_config(tls)
        .proxy(None)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .timeout_global(Some(CALL_TIMEOUT))
        .build()
        .new_agent()
}

fn read_reply(r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Reply, String> {
    let mut resp = r.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let body = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    Ok(Reply { status, body })
}

/// `text` with every copy of the key replaced.
fn redact(text: &str, key: &Secret) -> String {
    let k = key.expose();
    if k.is_empty() {
        text.to_string()
    } else {
        text.replace(k, REDACTED)
    }
}

/// The `error.message` of an API error body; the whole body when it has none.
fn error_message(body: &str) -> String {
    json::loads(body)
        .ok()
        .and_then(|v| {
            v.as_object()?
                .get("error")?
                .as_object()?
                .get("message")?
                .as_str()
                .map(str::to_string)
        })
        .unwrap_or_else(|| body.trim().to_string())
}

/// The per-connection check: one `POST <console>/v1/messages` asking `<provider>/<model>` for a
/// single token. `x-api-key` and `anthropic-version` are the measured headers; a good key and
/// model answer 200.
///
/// A failure is classified by [`classify`], except a 400 whose message names credit, which is
/// [`Failure::Credit`]. `detail` is the status and the server's message, with the key replaced
/// by `[redacted]` and cut to 200 characters.
pub fn console_check(ep: &Endpoints, key: &Secret, provider: &str, model: &str) -> CheckResult {
    let url = format!("{}/v1/messages", ep.console.trim_end_matches('/'));
    let mut msg = Map::new();
    msg.insert("role".into(), Value::Str("user".into()));
    msg.insert("content".into(), Value::Str("ping".into()));
    let mut req = Map::new();
    req.insert("model".into(), Value::Str(format!("{provider}/{model}")));
    req.insert("max_tokens".into(), Value::Int(Int::Small(1)));
    req.insert("messages".into(), Value::Array(vec![Value::Object(msg)]));
    let payload = json::dumps(&Value::Object(req), &json::COMPACT_SORTED);
    let sent = agent()
        .post(&url)
        .header("x-api-key", key.expose())
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .send(payload.as_str());
    match read_reply(sent) {
        Err(e) => {
            let text = redact(&e, key);
            CheckResult::Failed {
                failure: classify(None, &text),
                detail: cut(&text),
            }
        }
        Ok(Reply { status, .. }) if (200..300).contains(&status) => CheckResult::Ok,
        Ok(Reply { status, body }) => {
            let message = error_message(&body);
            let failure = if status == 400 && message.to_ascii_lowercase().contains("credit") {
                Failure::Credit
            } else {
                classify(Some(status), &body)
            };
            CheckResult::Failed {
                failure,
                detail: cut(&redact(&format!("HTTP {status}: {message}"), key)),
            }
        }
    }
}

/// The first [`DETAIL_CHARS`] characters of `text`.
fn cut(text: &str) -> String {
    text.chars().take(DETAIL_CHARS).collect()
}

/// The provider ids the Console connections use.
///
/// Measured (R2): the Console's `/v1/models` lists only bare model ids, never a `<provider>/`
/// prefix, so the ids cannot be found there. This makes no call and always says so; setup asks
/// the user to type the ids from the Console page. `ep` and `key` stay in the signature for the
/// day the Console lists its connections.
pub fn list_provider_ids(_ep: &Endpoints, _key: &Secret) -> Result<Vec<String>, String> {
    Err("Console lists no connections; type the provider ids from the Console page".into())
}

/// The Go usage: `GET <go_usage>` with the OpenCode key as a bearer token; the reply is
/// `{"usage": {"monthly" | "rolling" | "weekly": {"percent", "resetsAt", "status"}}}`. A window
/// the reply leaves out is `None`. An error never holds the key or the server's body.
pub fn go_usage(ep: &Endpoints, key: &Secret) -> Result<GoUsage, String> {
    let sent = agent()
        .get(&ep.go_usage)
        .header("authorization", format!("Bearer {}", key.expose()).as_str())
        .call();
    let Reply { status, body } =
        read_reply(sent).map_err(|e| format!("Go usage call failed: {}", redact(&e, key)))?;
    if !(200..300).contains(&status) {
        return Err(format!("Go usage call refused: HTTP {status}"));
    }
    let doc = json::loads(&body).map_err(|_| "Go usage reply is not JSON".to_string())?;
    let usage = doc
        .as_object()
        .and_then(|o| o.get("usage"))
        .and_then(Value::as_object)
        .ok_or("Go usage reply has no usage object")?;
    Ok(GoUsage {
        rolling_pct: percent(usage, "rolling"),
        weekly_pct: percent(usage, "weekly"),
        monthly_pct: percent(usage, "monthly"),
    })
}

/// `usage.<window>.percent`, an integer or a float.
fn percent(usage: &Map, window: &str) -> Option<f64> {
    match usage.get(window)?.as_object()?.get("percent")? {
        Value::Int(Int::Small(i)) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    }
}

// --- Stand-ins ----------------------------------------------------------------------------

// SWAP(Task 10): replace with `use crate::keyfile::Secret;` and drop `new` (build the key with
// `keyfile::read_key` in the tests).
/// The OpenCode key. It never prints.
pub struct Secret(String);

impl Secret {
    pub fn new(value: &str) -> Secret {
        Secret(value.to_string())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

// SWAP(Task 14): replace with `use crate::failover::{Failure, classify};`.
/// Why a call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Credit,
    Auth,
    Access,
    Quota { resets_at: Option<String> },
    Down,
}

// SWAP(Task 14): the plan's order, without the `resets_at` parsing.
pub fn classify(status: Option<u16>, text: &str) -> Failure {
    let lower = text.to_ascii_lowercase();
    if text.contains("Credit balance is too low") || status == Some(402) {
        Failure::Credit
    } else if status == Some(401) {
        Failure::Auth
    } else if text.contains("Model access is disabled") || status == Some(403) {
        Failure::Access
    } else if status == Some(429)
        || lower.contains("quota")
        || lower.contains("usage limit")
        || lower.contains("rate limit")
    {
        Failure::Quota { resets_at: None }
    } else {
        Failure::Down
    }
}
