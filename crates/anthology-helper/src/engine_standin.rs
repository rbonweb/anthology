//! Private stand-ins for the types other tasks own, so Task 17 builds on its own.
//!
//! Every item below is marked `// SWAP(Task <M>)`: once that task's branch is merged, delete this
//! file, point the `use` lines in `settings.rs`, `claude.rs` and `tests/claude_engine.rs` at the
//! real modules (`engine`, `filter`, `stream`) and drop the `pub mod engine_standin;` line.
//! The shapes follow the plan's published signatures.

use std::path::PathBuf;
use std::time::Duration;

use crate::config::EngineKind;
use crate::pairing::Endpoint;

// SWAP(Task 12): `Tokens` lives with the local stores.
/// Token counts of one assistant message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub output: u64,
}

// SWAP(Task 13): `filter::Filter`.
/// The per-job tool filter: tool rules for the command line and for the settings file.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub allow_rules: Vec<String>,
    pub deny_rules: Vec<String>,
}

// SWAP(Task 14): `engine::{Event, Next, EngineRun, EngineJob, Engine}`.
/// One parsed line of the worker's stream.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Init {
        api_key_source: Option<String>,
        model: Option<String>,
    },
    Assistant {
        id: Option<String>,
        tokens: Tokens,
    },
    ToolDenied,
    ApiError {
        status: Option<u16>,
        text: String,
    },
    Result {
        is_error: bool,
        text: String,
        cost_usd: Option<f64>,
    },
    Other,
}

/// What `EngineRun::next` found within its window.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Event(Event),
    Silent,
    Ended(i32),
}

/// A running worker.
pub trait EngineRun {
    fn next(&mut self, window: Duration) -> Next;
    fn stop(&mut self);
}

/// Everything an engine needs for one attempt.
#[derive(Clone, Debug)]
pub struct EngineJob {
    pub folder: PathBuf,
    pub run_dir: PathBuf,
    pub endpoint: Endpoint,
    pub model_id: String,
    pub brief: String,
    pub filter: Filter,
    pub mcp_config: Option<PathBuf>,
    pub key_helper: PathBuf,
    pub log: PathBuf,
}

/// An engine that can start a worker.
pub trait Engine {
    fn kind(&self) -> EngineKind;
    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String>;
}

// SWAP(Task 14): `stream::parse_line`. The stand-in tells nothing apart.
/// The event a stream line stands for.
pub fn parse_line(_line: &str) -> Event {
    Event::Other
}
