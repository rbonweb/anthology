//! The Anthology helper engine: the opt-in `anthology helper` command runs Haiku-tier and bulk
//! jobs on headless Claude Code against the user's OpenCode key.
//!
//! This crate holds the logic. `anthology-cli` adds the command and the gates that need
//! `anthology-runtime`. Only `anthology-cli` reads the process environment; every function here
//! takes an `&Env`.
//!
//! - [`pairing`]: the two endpoints and the pairing rule (no Claude model through Go).
//! - [`config`]: the roles, the connections and the private `config.json`.
//! - [`filter`]: the deny-first tool rules for one job, built from checked paths.
//! - [`mcp`]: the MCP servers a job may see, copied from the user's own Claude Code config.
//! - [`plugin_option`]: the Console provider ids as a plugin option, synced into the helper's own
//!   files at session start.
//! - [`keyfile`]: the key folder `~/.config/anthology-helper/`, its mode and link checks, and the
//!   redacted `Secret`.
//! - [`scripts`]: the per-run `apiKeyHelper` script and the `run-tests` Docker wrapper.
//! - [`scope`]: the files a job may change, and the check of what it changed against them.
//! - [`store`]: the locked JSON stores under `<ah>/helper/` and the shared token counts.
//! - [`record`]: the last finished jobs per model and mode (`record.json`).
//! - [`spend`]: what each connection spent per month (`spend.json`), for reporting only.
//! - [`status`]: which connections are marked failed (`connections-state.json`).
//! - [`session_check`]: the session-start check of Console Haiku and its 30-minute cache
//!   (`session-check.json`).
#![deny(unsafe_code)]

pub mod attempt;
pub mod brief;
pub mod claude;
pub mod commit;
pub mod config;
pub mod container;
pub mod engine;
pub mod failover;
pub mod filter;
pub mod gate;
pub mod http;
pub mod keyfile;
pub mod mcp;
pub mod pairing;
pub mod pgid;
pub mod plugin_option;
pub mod record;
pub mod report;
pub mod result;
pub mod run;
pub mod scope;
pub mod scripts;
pub mod session_check;
pub mod settings;
pub mod setup;
pub mod spend;
pub mod status;
pub mod store;
pub mod stream;
pub mod terms;
pub mod worktree;
