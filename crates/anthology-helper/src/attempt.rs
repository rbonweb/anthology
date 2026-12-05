//! One attempt: read a running worker to its end and say how it ended.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::engine::{EngineRun, Event, Next, Tokens};
use crate::failover::{Failure, classify};

/// What the worker must say about itself at the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expect {
    pub api_key_source: String,
    pub model: String,
}

/// How long to wait for the next event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Windows {
    /// Until the first model message.
    pub start: Duration,
    /// Between events once the worker has begun.
    pub stall: Duration,
}

/// How an attempt ended.
#[derive(Clone, Debug, PartialEq)]
pub enum AttemptEnd {
    Completed {
        text: String,
        cost_usd: Option<f64>,
        tokens: Tokens,
    },
    /// The worker's init is not the one the run was set up for (for example a saved plan login
    /// instead of the helper key).
    InitMismatch(String),
    Failed(Failure),
    /// The worker went silent after it had begun.
    Stalled,
    /// The worker ended with no usable result. `code` is its exit code, or -1 when it was still
    /// running when it reported the error.
    Crashed {
        code: i32,
        text: String,
    },
}

impl AttemptEnd {
    /// The same end with no cost. The Go route reports a cost it cannot price (`costBasis`
    /// `unknown`), so the caller of a Go run drops it; a Console run keeps the cost the result
    /// event carries.
    pub fn ignoring_cost(self) -> AttemptEnd {
        match self {
            AttemptEnd::Completed { text, tokens, .. } => AttemptEnd::Completed {
                text,
                cost_usd: None,
                tokens,
            },
            other => other,
        }
    }
}

/// Reads `run` until it ends. Every line the worker prints counts as activity for the windows
/// (the engine passes stderr lines on as `Event::Other`). `drive` stops the run whenever it ends
/// the attempt itself: an init mismatch, silence, an API error. After `Completed` and `Crashed`
/// the process is over or ending on its own, and the caller still owns the run.
pub fn drive(run: &mut dyn EngineRun, expect: &Expect, w: &Windows) -> AttemptEnd {
    // A message id can arrive on several lines with the same usage: each id counts once.
    let mut by_id: BTreeMap<String, Tokens> = BTreeMap::new();
    let mut unnamed = Tokens::default();
    let mut working = false;
    loop {
        let window = if working { w.stall } else { w.start };
        match run.next(window) {
            Next::Silent => {
                run.stop();
                return if working {
                    AttemptEnd::Stalled
                } else {
                    AttemptEnd::Failed(Failure::Down)
                };
            }
            Next::Ended(code) => {
                return AttemptEnd::Crashed {
                    code,
                    text: format!("the worker ended with code {code} and no result"),
                };
            }
            Next::Event(Event::Init {
                api_key_source,
                model,
            }) => {
                if api_key_source.as_deref() != Some(expect.api_key_source.as_str()) {
                    run.stop();
                    let got = api_key_source.as_deref().unwrap_or("missing");
                    return AttemptEnd::InitMismatch(format!("apiKeySource {got}"));
                }
                if model.as_deref() != Some(expect.model.as_str()) {
                    run.stop();
                    let got = model.as_deref().unwrap_or("missing");
                    return AttemptEnd::InitMismatch(format!("model {got}"));
                }
            }
            Next::Event(Event::Assistant { id, tokens }) => {
                working = true;
                match id {
                    Some(id) => {
                        by_id.insert(id, tokens);
                    }
                    None => unnamed = add(unnamed, tokens),
                }
            }
            Next::Event(Event::ApiError { status, text }) => {
                // Claude Code retries a 401, 403 or 429 for minutes: the first sign decides, and
                // the worker is stopped rather than waited for.
                run.stop();
                return AttemptEnd::Failed(classify(status, &text));
            }
            Next::Event(Event::Result {
                is_error,
                text,
                cost_usd,
            }) => {
                if !is_error {
                    let tokens = by_id.values().fold(unnamed, |a, t| add(a, *t));
                    return AttemptEnd::Completed {
                        text,
                        cost_usd,
                        tokens,
                    };
                }
                // The closing error of a run nothing else classified. The text is all it gives
                // here; `api_error_status` rides on the error lines before it.
                return match classify(None, &text) {
                    Failure::Down => AttemptEnd::Crashed { code: -1, text },
                    failure => {
                        run.stop();
                        AttemptEnd::Failed(failure)
                    }
                };
            }
            Next::Event(Event::Other) => {}
        }
    }
}

fn add(a: Tokens, b: Tokens) -> Tokens {
    Tokens {
        input: a.input.saturating_add(b.input),
        cache_read: a.cache_read.saturating_add(b.cache_read),
        cache_write: a.cache_write.saturating_add(b.cache_write),
        output: a.output.saturating_add(b.output),
    }
}
