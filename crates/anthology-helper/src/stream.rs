//! The Claude Code stream: one `--output-format stream-json` line becomes one [`Event`].
//!
//! A line that is not JSON, or has a type this file does not name, is [`Event::Other`]. That
//! includes the "Permission mode forced to default" notice, which the worker prints beside the
//! stream. An API-error line that holds `unrecognized_model` (the provider does not know the
//! model's limits, and the run goes on) is `Other` too: it ends nothing.

use anthology_pycompat::json::{Map, Value, loads};

use crate::engine::{Event, Tokens};

/// The words of two notices that are not failures.
const NOT_FAILURES: [&str; 2] = ["unrecognized_model", "Permission mode forced to default"];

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
        Some("api_error") => {
            let text = first_text(obj, &["error", "message", "text"]);
            api_error(status_of(obj, &text), text)
        }
        _ => Event::Other,
    }
}

fn assistant(obj: &Map) -> Event {
    let message = obj.get("message").and_then(Value::as_object);
    if obj.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
        let mut text = message.map(content_text).unwrap_or_default();
        if text.is_empty() {
            text = first_text(obj, &["error"]);
        }
        return api_error(status_of(obj, &text), text);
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

/// The first of these keys that holds text. A key that holds an object gives that object's
/// `message`.
fn first_text(obj: &Map, keys: &[&str]) -> String {
    for k in keys {
        match obj.get(k) {
            Some(Value::Str(s)) => return s.clone(),
            Some(Value::Object(o)) => {
                if let Some(s) = str_of(o, "message") {
                    return s.to_string();
                }
            }
            _ => {}
        }
    }
    String::new()
}

/// The HTTP status of an error line: a numeric status field, else the number after `API Error:`
/// in its text.
fn status_of(obj: &Map, text: &str) -> Option<u16> {
    for k in ["api_error_status", "error_status", "status"] {
        if let Some(n) = obj.get(k).and_then(Value::as_i64) {
            return u16::try_from(n).ok();
        }
    }
    let rest = text.split("API Error:").nth(1)?.trim_start();
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() == 3 {
        return digits.parse().ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_init_line_gives_the_source_and_the_model() {
        let line = r#"{"type":"system","subtype":"init","apiKeySource":"apiKeyHelper","model":"p/claude-haiku-5-5"}"#;
        assert_eq!(
            parse_line(line),
            Event::Init {
                api_key_source: Some("apiKeyHelper".to_string()),
                model: Some("p/claude-haiku-5-5".to_string()),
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
        let line = r#"{"type":"assistant","message":{"id":"m1","content":[],"usage":{"input_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":4,"output_tokens":5}}}"#;
        assert_eq!(
            parse_line(line),
            Event::Assistant {
                id: Some("m1".to_string()),
                tokens: Tokens {
                    input: 2,
                    cache_read: 4,
                    cache_write: 3,
                    output: 5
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
        let line = r#"{"type":"assistant","isApiErrorMessage":true,"message":{"id":"x","content":[{"type":"text","text":"API Error: 403 {\"error\":\"no\"}"}]}}"#;
        assert_eq!(
            parse_line(line),
            Event::ApiError {
                status: Some(403),
                text: "API Error: 403 {\"error\":\"no\"}".to_string()
            }
        );
    }

    #[test]
    fn a_system_api_error_gives_status_and_text() {
        let line =
            r#"{"type":"system","subtype":"api_error","error_status":429,"error":"slow down"}"#;
        assert_eq!(
            parse_line(line),
            Event::ApiError {
                status: Some(429),
                text: "slow down".to_string()
            }
        );
    }

    #[test]
    fn a_result_gives_the_flag_text_and_cost() {
        let line = r#"{"type":"result","is_error":false,"result":"ok","total_cost_usd":0.5}"#;
        assert_eq!(
            parse_line(line),
            Event::Result {
                is_error: false,
                text: "ok".to_string(),
                cost_usd: Some(0.5)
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
    }

    #[test]
    fn other_lines_are_other() {
        for line in [
            "",
            "not json",
            "[1,2]",
            r#"{"type":"user","message":{}}"#,
            r#"{"type":"system","subtype":"hook_started"}"#,
            r#"{"no":"type"}"#,
        ] {
            assert_eq!(parse_line(line), Event::Other, "{line}");
        }
    }

    #[test]
    fn the_two_notices_are_other_even_as_errors() {
        let line = r#"{"type":"system","subtype":"api_error","error":"unrecognized_model: x"}"#;
        assert_eq!(parse_line(line), Event::Other);
        let line = "\u{26a0} Permission mode forced to default \u{2014} CLAUDE_CODE_SUBPROCESS_ENV_SCRUB is set";
        assert_eq!(parse_line(line), Event::Other);
    }

    #[test]
    fn a_worker_that_says_the_word_is_still_an_assistant() {
        let line = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"unrecognized_model"}],"usage":{"output_tokens":1}}}"#;
        assert!(matches!(parse_line(line), Event::Assistant { .. }));
    }
}
