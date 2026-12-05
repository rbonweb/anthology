//! The engine interface: what a worker program must offer so that one attempt can be driven the
//! same way whatever runs the job. Claude Code is the only engine today.

use std::path::PathBuf;
use std::time::Duration;

use crate::config::EngineKind;
use crate::pairing::Endpoint;

// SWAP(Task 12): drop this struct and write `pub use crate::store::Tokens;` instead.
/// Tokens a run used, split the way the provider bills them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

// SWAP(Task 13): drop this struct and write `pub use crate::filter::Filter;` instead.
/// The tools a job may use: the deny-first filter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub allow_rules: Vec<String>,
    pub deny_rules: Vec<String>,
}

/// One thing the worker said, reduced to what the driver needs.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The worker started: where its key came from and which model it will call.
    Init {
        api_key_source: Option<String>,
        model: Option<String>,
    },
    /// A model message. `tokens` is that line's usage; the same `id` can come on several lines.
    Assistant { id: Option<String>, tokens: Tokens },
    /// A tool call the worker's filter refused.
    ToolDenied,
    /// The provider refused a request.
    ApiError { status: Option<u16>, text: String },
    /// The worker's last word.
    Result {
        is_error: bool,
        text: String,
        cost_usd: Option<f64>,
    },
    /// Anything else. It still shows that the worker is alive.
    Other,
}

/// What a wait on the worker gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Event(Event),
    /// Nothing came inside the window.
    Silent,
    /// The process ended with this exit code.
    Ended(i32),
}

/// A running worker.
pub trait EngineRun {
    /// Waits up to `window` for the next event.
    fn next(&mut self, window: Duration) -> Next;
    /// Ends the process.
    fn stop(&mut self);
}

/// Everything an engine needs to start one attempt.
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

/// A program that can run a job.
pub trait Engine {
    fn kind(&self) -> EngineKind;
    fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String>;
}
