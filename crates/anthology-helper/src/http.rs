//! The OpenCode HTTP calls (Task 18): the per-connection check call, the provider-id listing and
//! the Go usage read.
//!
//! Every call carries the OpenCode key, so nothing here prints it: errors, `detail` text and the
//! text handed to [`classify`] have the key value replaced by `[redacted]` first. A proxy URL may
//! hold credentials; it and its credentials are redacted the same way.
//!
//! Rules of the client:
//! - https only, unless the host is loopback (so a test server works and a key never crosses a
//!   network in clear text);
//! - redirects are never followed (a redirect must not carry the key to another host);
//! - a reply body is read up to [`BODY_CAP`] bytes, and not at all for a good check call;
//! - the proxy is the one in [`Endpoints::proxy`]; none when it is unset (only `anthology-cli`
//!   reads the process environment, and it fills that field).

use std::fmt;
use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

use anthology_pycompat::json::{self, Int, Map, Value};
use ureq::Agent;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::failover::{Failure, classify};
use crate::keyfile::Secret;
use crate::pairing::CONSOLE_URL;

/// The Go usage read (measured: `GET` with the OpenCode key as a bearer token).
pub const GO_USAGE_URL: &str = "https://opencode.ai/inference/go/v1/usage";

const USER_AGENT: &str = "anthology-helper";
/// Every call is cut off after this long. The check call asks a model for one token.
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
/// The most bytes of a reply body that are read.
pub const BODY_CAP: u64 = 64 * 1024;
/// The most characters of a server's reply that [`CheckResult::Failed`] keeps.
const DETAIL_CHARS: usize = 200;
const REDACTED: &str = "[redacted]";
const NOT_HTTPS: &str = "refusing to send the key: the endpoint is not https and not loopback";
const BAD_PROXY: &str = "the proxy setting is not a valid proxy URL";

/// The OpenCode URLs and the proxy. [`Default`] holds the real URLs and no proxy; tests point the
/// URLs at the test server.
#[derive(Clone)]
pub struct Endpoints {
    /// The Console base URL: `/v1/messages` hangs off it.
    pub console: String,
    /// The full URL of the Go usage read.
    pub go_usage: String,
    /// The proxy URL (it may hold credentials). `None`: connect directly.
    pub proxy: Option<String>,
}

impl Default for Endpoints {
    fn default() -> Endpoints {
        Endpoints {
            console: CONSOLE_URL.to_string(),
            go_usage: GO_USAGE_URL.to_string(),
            proxy: None,
        }
    }
}

/// Prints the proxy as `[redacted]`: its URL may hold credentials.
impl fmt::Debug for Endpoints {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Endpoints")
            .field("console", &self.console)
            .field("go_usage", &self.go_usage)
            .field("proxy", &self.proxy.as_ref().map(|_| REDACTED))
            .finish()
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
    /// Each window the reply names, with its reset time and status as the service wrote them.
    pub windows: Vec<GoWindow>,
}

/// One window of the Go usage reply: `usage.<name>.{percent, resetsAt, status}`.
#[derive(Clone, Debug, PartialEq)]
pub struct GoWindow {
    /// `rolling`, `weekly` or `monthly`.
    pub name: &'static str,
    pub percent: Option<f64>,
    pub resets_at: Option<String>,
    pub status: Option<String>,
}

impl GoWindow {
    /// Is the window used up: at 100 percent or more, or in a status other than `ok`?
    pub fn exhausted(&self) -> bool {
        self.percent.is_some_and(|p| p >= 100.0)
            || self
                .status
                .as_deref()
                .is_some_and(|s| !s.eq_ignore_ascii_case("ok"))
    }
}

/// A reply: its status, its body text (empty when it was not read) and its `retry-after` header.
struct Reply {
    status: u16,
    body: String,
    retry_after: Option<String>,
}

/// What to keep out of every message: the key, and the proxy URL with its credentials.
struct Redact(Vec<String>);

impl Redact {
    fn new(key: &Secret, proxy: Option<&str>) -> Redact {
        let mut secrets = vec![key.expose().to_string()];
        if let Some(p) = proxy {
            secrets.push(p.to_string());
            if let Some(userinfo) = userinfo(p) {
                secrets.push(userinfo.to_string());
                if let Some((_, pass)) = userinfo.split_once(':') {
                    secrets.push(pass.to_string());
                }
            }
        }
        secrets.retain(|s| !s.is_empty());
        // The longest first: the URL before its credentials, the credentials before the password.
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        Redact(secrets)
    }

    fn apply(&self, text: &str) -> String {
        self.0
            .iter()
            .fold(text.to_string(), |t, s| t.replace(s.as_str(), REDACTED))
    }
}

/// The part before `@` in the authority of a URL.
fn userinfo(url: &str) -> Option<&str> {
    authority(url)?.rsplit_once('@').map(|(user, _)| user)
}

/// The authority of a URL: between `://` and the next `/`, `?` or `#`.
fn authority(url: &str) -> Option<&str> {
    url.split_once("://")?.1.split(['/', '?', '#']).next()
}

/// `Ok` for an https URL, and for an http URL whose host is loopback (`localhost`, `127.0.0.0/8`,
/// `::1`). An authority with credentials is never loopback.
fn https_or_loopback(url: &str) -> Result<(), String> {
    let refuse = || Err(NOT_HTTPS.to_string());
    let Some((scheme, _)) = url.split_once("://") else {
        return refuse();
    };
    if scheme.eq_ignore_ascii_case("https") {
        return Ok(());
    }
    if !scheme.eq_ignore_ascii_case("http") {
        return refuse();
    }
    let Some(auth) = authority(url).filter(|a| !a.contains('@')) else {
        return refuse();
    };
    let host = match auth.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or(""),
        None => match auth.rsplit_once(':') {
            Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
            _ => auth,
        },
    };
    let loopback = host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
    if loopback { Ok(()) } else { refuse() }
}

/// One agent per call: TLS through the OS trust store (as the installer's fetch does), no
/// redirects, the proxy of `ep` (none when unset). A proxy that does not parse is an error that
/// does not echo it.
fn agent(ep: &Endpoints) -> Result<Agent, String> {
    let proxy = match ep.proxy.as_deref() {
        None => None,
        Some(p) => Some(ureq::Proxy::new(p).map_err(|_| BAD_PROXY.to_string())?),
    };
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    Ok(Agent::config_builder()
        .tls_config(tls)
        .proxy(proxy)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .user_agent(USER_AGENT)
        .timeout_global(Some(CALL_TIMEOUT))
        .build()
        .new_agent())
}

/// The reply of a call. The body is read (up to [`BODY_CAP`] bytes) only when `want_body` says so
/// for the status.
fn read_reply(
    r: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    want_body: fn(u16) -> bool,
) -> Result<Reply, String> {
    let mut resp = r.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut raw = Vec::new();
    if want_body(status) {
        resp.body_mut()
            .as_reader()
            .take(BODY_CAP)
            .read_to_end(&mut raw)
            .map_err(|e| e.to_string())?;
    }
    Ok(Reply {
        status,
        body: String::from_utf8_lossy(&raw).into_owned(),
        retry_after,
    })
}

fn is_success(status: u16) -> bool {
    (200..300).contains(&status)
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

/// The first [`DETAIL_CHARS`] characters of `text`.
fn cut(text: &str) -> String {
    text.chars().take(DETAIL_CHARS).collect()
}

/// The per-connection check: one `POST <console>/v1/messages` asking `<provider>/<model>` for a
/// single token. `x-api-key` and `anthropic-version` are the measured headers; a good key and
/// model answer 200, and the reply body is not read.
///
/// A failure is classified by [`classify`] over the redacted body (and the `retry-after` header,
/// so a quota carries its reset time), except a 400 whose message names credit, which is
/// [`Failure::Credit`]. `detail` is the status and the server's message, with the key replaced
/// by `[redacted]` and cut to 200 characters.
pub fn console_check(ep: &Endpoints, key: &Secret, provider: &str, model: &str) -> CheckResult {
    match console_probe(ep, key, provider, model) {
        Probe::Ok => CheckResult::Ok,
        Probe::Transport { failure, detail }
        | Probe::Reply {
            failure, detail, ..
        } => CheckResult::Failed { failure, detail },
    }
}

/// What [`console_probe`] saw. Unlike [`CheckResult`] it keeps apart a call that got no reply
/// (offline, DNS, TLS, a proxy, a refused connection, a cut-off) and a reply that refused it.
#[derive(Clone, Debug)]
pub enum Probe {
    Ok,
    /// No HTTP reply came back, or the call was not sent. `failure` is what [`classify`] makes of
    /// the redacted error text, and `detail` is that text cut to 200 characters.
    Transport {
        failure: Failure,
        detail: String,
    },
    /// A reply that is not a success. `own_error` is true when the body is an API error object,
    /// `{"error": {...}}`, as the Console writes its own refusals; a proxy's or a gateway's page is
    /// not.
    Reply {
        status: u16,
        failure: Failure,
        detail: String,
        own_error: bool,
    },
}

/// [`console_check`], keeping what kind of failure it was ([`Probe`]).
pub fn console_probe(ep: &Endpoints, key: &Secret, provider: &str, model: &str) -> Probe {
    let redact = Redact::new(key, ep.proxy.as_deref());
    let down = |text: &str| Probe::Transport {
        failure: classify(None, &redact.apply(text)),
        detail: cut(&redact.apply(text)),
    };
    let url = format!("{}/v1/messages", ep.console.trim_end_matches('/'));
    if let Err(e) = https_or_loopback(&url) {
        return down(&e);
    }
    let agent = match agent(ep) {
        Ok(a) => a,
        Err(e) => return down(&e),
    };
    let mut msg = Map::new();
    msg.insert("role".into(), Value::Str("user".into()));
    msg.insert("content".into(), Value::Str("ping".into()));
    let mut req = Map::new();
    req.insert("model".into(), Value::Str(format!("{provider}/{model}")));
    req.insert("max_tokens".into(), Value::Int(Int::Small(1)));
    req.insert("messages".into(), Value::Array(vec![Value::Object(msg)]));
    let payload = json::dumps(&Value::Object(req), &json::COMPACT_SORTED);
    let sent = agent
        .post(&url)
        .header("x-api-key", key.expose())
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .send(payload.as_str());
    match read_reply(sent, |s| !is_success(s)) {
        Err(e) => down(&e),
        Ok(Reply { status, .. }) if is_success(status) => Probe::Ok,
        Ok(Reply {
            status,
            body,
            retry_after,
        }) => {
            let body = redact.apply(&body);
            let message = error_message(&body);
            let own_error = is_error_object(&body);
            let failure = if status == 400 && message.to_ascii_lowercase().contains("credit") {
                Failure::Credit
            } else {
                let text = match retry_after {
                    Some(v) => format!("{body}\nretry-after: {}", redact.apply(&v)),
                    None => body,
                };
                classify(Some(status), &text)
            };
            Probe::Reply {
                status,
                failure,
                detail: cut(&format!("HTTP {status}: {message}")),
                own_error,
            }
        }
    }
}

/// Is the body a JSON object with an `error` object in it?
fn is_error_object(body: &str) -> bool {
    json::loads(body)
        .ok()
        .and_then(|v| v.as_object()?.get("error")?.as_object().map(|_| ()))
        .is_some()
}

/// The provider ids the Console connections use.
///
/// Measured (R2): the Console's `/v1/models` lists only bare model ids, never a `<provider>/`
/// prefix, so the ids cannot be found there. This makes no call and always says so; setup asks
/// the user to type the ids from the Console page. `ep` stays in the signature for the day the
/// Console lists its connections; a call then needs the key, and the signature gains it again.
pub fn list_provider_ids(_ep: &Endpoints) -> Result<Vec<String>, String> {
    Err("Console lists no connections; type the provider ids from the Console page".into())
}

/// The Go usage: `GET <go_usage>` with the OpenCode key as a bearer token; the reply is
/// `{"usage": {"monthly" | "rolling" | "weekly": {"percent", "resetsAt", "status"}}}`. A window
/// the reply leaves out is `None`. An error never holds the key, the proxy credentials or the
/// server's body.
pub fn go_usage(ep: &Endpoints, key: &Secret) -> Result<GoUsage, String> {
    let redact = Redact::new(key, ep.proxy.as_deref());
    https_or_loopback(&ep.go_usage)?;
    let sent = agent(ep)?
        .get(&ep.go_usage)
        .header("authorization", format!("Bearer {}", key.expose()).as_str())
        .call();
    let Reply { status, body, .. } = read_reply(sent, |_| true)
        .map_err(|e| format!("Go usage call failed: {}", redact.apply(&e)))?;
    if !is_success(status) {
        return Err(format!("Go usage call refused: HTTP {status}"));
    }
    let doc = json::loads(&body).map_err(|_| "Go usage reply is not JSON".to_string())?;
    let usage = doc
        .as_object()
        .and_then(|o| o.get("usage"))
        .and_then(Value::as_object)
        .ok_or("Go usage reply has no usage object")?;
    let windows = ["rolling", "weekly", "monthly"]
        .into_iter()
        .filter_map(|name| {
            let window = usage.get(name)?.as_object()?;
            let text = |key: &str| window.get(key).and_then(Value::as_str).map(str::to_string);
            Some(GoWindow {
                name,
                percent: percent(usage, name),
                resets_at: text("resetsAt"),
                status: text("status"),
            })
        })
        .collect();
    Ok(GoUsage {
        rolling_pct: percent(usage, "rolling"),
        weekly_pct: percent(usage, "weekly"),
        monthly_pct: percent(usage, "monthly"),
        windows,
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
