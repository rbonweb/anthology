//! The two OpenCode endpoints and the pairing rule (owner, hard): no Claude model runs through
//! Go, and the Console endpoint runs Claude models only.
//!
//! The model name is the part of an id after the last `/`. It counts as Claude when, lowercased,
//! it starts with `claude-`. Provider ids are data (they live in the connections of the config);
//! none appears here.

use std::fmt;

/// The Console (bring-your-own-key) endpoint. It runs Claude models.
pub const CONSOLE_URL: &str = "https://opencode.ai/inference/anthropic";
/// The Go endpoint. It never runs a Claude model.
pub const GO_URL: &str = "https://opencode.ai/inference/go/anthropic";

/// Which OpenCode endpoint a role talks to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Endpoint {
    Console,
    Go,
}

impl Endpoint {
    /// The `ANTHROPIC_BASE_URL` of this endpoint.
    pub fn base_url(self) -> &'static str {
        match self {
            Endpoint::Console => CONSOLE_URL,
            Endpoint::Go => GO_URL,
        }
    }

    /// The name used in the config file: `console` or `go`.
    pub fn name(self) -> &'static str {
        match self {
            Endpoint::Console => "console",
            Endpoint::Go => "go",
        }
    }

    /// The endpoint for a config name; `None` for any other text.
    pub fn parse(s: &str) -> Option<Endpoint> {
        match s {
            "console" => Some(Endpoint::Console),
            "go" => Some(Endpoint::Go),
            _ => None,
        }
    }
}

/// The model name of an id: the part after the last `/` (the whole id when it has none).
pub fn model_name(id: &str) -> &str {
    id.rsplit('/').next().unwrap_or(id)
}

/// Whether the id names a Claude model: its model name, lowercased, starts with `claude-`.
pub fn is_claude(id: &str) -> bool {
    model_name(id).to_ascii_lowercase().starts_with("claude-")
}

/// A refused endpoint and model pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairError {
    ClaudeOnGo { model: String },
    NotClaudeOnConsole { model: String },
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PairError::ClaudeOnGo { model } => write!(
                f,
                "the go endpoint never runs a Claude model ({model}); Claude models run only on console"
            ),
            PairError::NotClaudeOnConsole { model } => {
                write!(f, "the console endpoint runs Claude models only ({model})")
            }
        }
    }
}

impl std::error::Error for PairError {}

/// Refuses `go` with a Claude model and `console` with any other model.
pub fn check_pair(endpoint: Endpoint, model: &str) -> Result<(), PairError> {
    match (endpoint, is_claude(model)) {
        (Endpoint::Go, true) => Err(PairError::ClaudeOnGo {
            model: model.to_string(),
        }),
        (Endpoint::Console, false) => Err(PairError::NotClaudeOnConsole {
            model: model.to_string(),
        }),
        _ => Ok(()),
    }
}
