//! The Claude Code stream: one `--output-format stream-json` line becomes one [`Event`].
//!
//! The engine feeds this every line the worker prints, on stdout or stderr. A line that is not
//! JSON (the stderr `unrecognized_model` line, the "Permission mode forced to default" notice) or
//! has a type this file does not name is [`Event::Other`]: it ends nothing, and it still shows
//! that the worker is alive.
//!
//! How a failure shows (Claude Code 2.1.332, measured; see `tests/data/stream/`):
//!
//! | line | event |
//! |---|---|
//! | `system`/`api_retry` with `error_status` 401, 403 or 429 | `ApiError` at once: Claude Code goes on retrying for minutes |
//! | `system`/`api_retry` with any other status or none | `Other`: a retry of a transient error |
//! | `assistant` with `is_api_error_message` | `ApiError` (`api_error_status`, the message text) |
//! | `result` with `is_error` | `Result` |

use anthology_pycompat::json::{Map, Value, loads};

use crate::engine::{Event, Tokens};

/// The words of two notices that are not failures.
const NOT_FAILURES: [&str; 2] = ["unrecognized_model", "Permission mode forced to default"];

/// The statuses Claude Code retries for minutes, and that decide a failure at the first retry.
const FATAL_RETRY: [u16; 3] = [401, 403, 429];

/// Reads one stream line.
pub fn parse_line(line: &str) -> Event {
    let Ok(value) = loads(line.trim()) else {
        return Event::Other;
    };
    let Some(obj) = value.as_object() else {
        return Event::Other;
    };
    match str_of(obj, "type") {
        Some("system") => system(obj),
        Some("assistant") => assistant(obj),
        Some("result") => result(obj),
        _ => Event::Other,
    }
}

fn system(obj: &Map) -> Event {
    match str_of(obj, "subtype") {
        Some("init") => Event::Init {
            api_key_source: str_of(obj, "apiKeySource").map(str::to_string),
            model: str_of(obj, "model").map(str::to_string),
        },
        Some("api_retry") => {
            let status = obj
                .get("error_status")
                .and_then(Value::as_i64)
                .and_then(|n| u16::try_from(n).ok());
            match status {
                Some(s) if FATAL_RETRY.contains(&s) => api_error(
                    Some(s),
                    str_of(obj, "error").unwrap_or_default().to_string(),
                ),
                _ => Event::Other,
            }
        }
        _ => Event::Other,
    }
}

fn assistant(obj: &Map) -> Event {
    let message = obj.get("message").and_then(Value::as_object);
    if obj.get("is_api_error_message").and_then(Value::as_bool) == Some(true) {
        let status = obj
            .get("api_error_status")
            .and_then(Value::as_i64)
            .and_then(|n| u16::try_from(n).ok());
        let text = message.map(content_text).unwrap_or_default();
        return api_error(status, text);
    }
    let Some(message) = message else {
        return Event::Other;
    };
    Event::Assistant {
        id: str_of(message, "id").map(str::to_string),
        tokens: message
            .get("usage")
            .and_then(Value::as_object)
            .map(tokens_of)
            .unwrap_or_default(),
    }
}

fn result(obj: &Map) -> Event {
    Event::Result {
        is_error: obj
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        text: str_of(obj, "result").unwrap_or_default().to_string(),
        cost_usd: obj.get("total_cost_usd").and_then(number),
    }
}

/// An API error, unless its text is one of the notices that are not failures.
fn api_error(status: Option<u16>, text: String) -> Event {
    if NOT_FAILURES.iter().any(|w| text.contains(w)) {
        return Event::Other;
    }
    Event::ApiError { status, text }
}

fn tokens_of(usage: &Map) -> Tokens {
    let n = |k: &str| {
        usage
            .get(k)
            .and_then(Value::as_i64)
            .map_or(0, |v| u64::try_from(v).unwrap_or(0))
    };
    Tokens {
        input: n("input_tokens"),
        cache_read: n("cache_read_input_tokens"),
        cache_write: n("cache_creation_input_tokens"),
        output: n("output_tokens"),
    }
}

fn str_of<'a>(obj: &'a Map, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str)
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Int(_) => v.as_i64().map(|i| i as f64),
        _ => None,
    }
}

/// The text blocks of a message, joined by newlines.
fn content_text(message: &Map) -> String {
    let Some(blocks) = message.get("content").and_then(Value::as_array) else {
        return String::new();
    };
    let parts: Vec<&str> = blocks
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|b| str_of(b, "text"))
        .collect();
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str, needle: &str) -> String {
        let path = format!(
            "{}/tests/data/stream/{name}.jsonl",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        text.lines()
            .find(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("{name}: no line with {needle}"))
            .to_string()
    }

    #[test]
    fn the_init_line_gives_the_source_and_the_model() {
        let line = fixture("ok", r#""subtype":"init""#);
        assert_eq!(
            parse_line(&line),
            Event::Init {
                api_key_source: Some("apiKeyHelper".to_string()),
                model: Some("spike-provider/claude-haiku-5-5".to_string()),
            }
        );
        assert_eq!(
            parse_line(r#"{"type":"system","subtype":"init"}"#),
            Event::Init {
                api_key_source: None,
                model: None
            }
        );
    }

    #[test]
    fn an_assistant_line_gives_its_id_and_usage() {
        let line = fixture("live-ok", r#""type":"assistant""#);
        assert_eq!(
            parse_line(&line),
            Event::Assistant {
                id: Some("msg_011ChirCeBch16RvUJyCWFkx".to_string()),
                tokens: Tokens {
                    input: 2,
                    cache_read: 16836,
                    cache_write: 3902,
                    output: 4
                },
            }
        );
    }

    #[test]
    fn an_assistant_line_without_usage_counts_nothing() {
        let line = r#"{"type":"assistant","message":{"id":"m1","content":[]}}"#;
        assert_eq!(
            parse_line(line),
            Event::Assistant {
                id: Some("m1".to_string()),
                tokens: Tokens::default()
            }
        );
    }

    #[test]
    fn a_marked_assistant_error_gives_status_and_text() {
        let line = fixture("access-403", r#""is_api_error_message":true"#);
        assert_eq!(
            parse_line(&line),
            Event::ApiError {
                status: Some(403),
                text: "Failed to authenticate. API Error: 403 Model access is disabled".to_string()
            }
        );
        let line = fixture("credit-low", r#""is_api_error_message":true"#);
        assert_eq!(
            parse_line(&line),
            Event::ApiError {
                status: Some(400),
                text: "Credit balance is too low".to_string()
            }
        );
    }

    #[test]
    fn the_first_retry_of_a_fatal_status_is_an_error() {
        for (name, status, text) in [
            ("auth-401", 401, "authentication_failed"),
            ("access-403", 403, "authentication_failed"),
            ("quota-429", 429, "rate_limit"),
        ] {
            let line = fixture(name, r#""subtype":"api_retry""#);
            assert_eq!(
                parse_line(&line),
                Event::ApiError {
                    status: Some(status),
                    text: text.to_string()
                },
                "{name}"
            );
        }
    }

    #[test]
    fn a_retry_of_any_other_status_is_only_activity() {
        for line in [
            r#"{"type":"system","subtype":"api_retry","attempt":1,"error_status":500,"error":"server_error"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":1,"error_status":null,"error":"unknown"}"#,
            r#"{"type":"system","subtype":"api_retry","attempt":1}"#,
        ] {
            assert_eq!(parse_line(line), Event::Other, "{line}");
        }
    }

    #[test]
    fn a_result_gives_the_flag_text_and_cost() {
        let line = fixture("ok", r#""type":"result""#);
        assert_eq!(
            parse_line(&line),
            Event::Result {
                is_error: false,
                text: "ok".to_string(),
                cost_usd: Some(3.5000000000000004e-06)
            }
        );
        let line = r#"{"type":"result","is_error":true,"result":"bad","total_cost_usd":2}"#;
        assert_eq!(
            parse_line(line),
            Event::Result {
                is_error: true,
                text: "bad".to_string(),
                cost_usd: Some(2.0)
            }
        );
        let line = r#"{"type":"result","is_error":false,"result":"x"}"#;
        assert_eq!(
            parse_line(line),
            Event::Result {
                is_error: false,
                text: "x".to_string(),
                cost_usd: None
            }
        );
    }

    #[test]
    fn other_lines_are_other() {
        for line in [
            "",
            "not json",
            "[1,2]",
            r#"{"type":"user","message":{}}"#,
            r#"{"type":"system","subtype":"hook_started"}"#,
            r#"{"type":"system","subtype":"thinking_tokens","tokens":12}"#,
            r#"{"no":"type"}"#,
        ] {
            assert_eq!(parse_line(line), Event::Other, "{line}");
        }
    }

    #[test]
    fn the_two_notices_are_other() {
        let line =
            r#"[claude-code:unrecognized_model] {"model":"glm-5.3-flash","query_source":"sdk"}"#;
        assert_eq!(parse_line(line), Event::Other);
        let line = "\u{26a0} Permission mode forced to default \u{2014} CLAUDE_CODE_SUBPROCESS_ENV_SCRUB is set";
        assert_eq!(parse_line(line), Event::Other);
        // Even as the text of an error line.
        let line = r#"{"type":"assistant","is_api_error_message":true,"api_error_status":400,"message":{"id":"x","content":[{"type":"text","text":"unrecognized_model"}]}}"#;
        assert_eq!(parse_line(line), Event::Other);
    }

    #[test]
    fn a_worker_that_says_the_word_is_still_an_assistant() {
        let line = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"unrecognized_model"}],"usage":{"output_tokens":1}}}"#;
        assert!(matches!(parse_line(line), Event::Assistant { .. }));
    }
}
