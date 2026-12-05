//! The Anthology helper engine: the opt-in `anthology helper` command runs Haiku-tier and bulk
//! jobs on headless Claude Code against the user's OpenCode key.
//!
//! This crate holds the logic. `anthology-cli` adds the command and the gates that need
//! `anthology-runtime`. Only `anthology-cli` reads the process environment; every function here
//! takes an `&Env`.
//!
//! - [`pairing`]: the two endpoints and the pairing rule (no Claude model through Go).
//! - [`config`]: the roles, the connections and the private `config.json`.
//! - [`keyfile`]: the key folder `~/.config/anthology-helper/`, its mode and link checks, and the
//!   redacted `Secret`.
//! - [`scripts`]: the per-run `apiKeyHelper` script and the `run-tests` Docker wrapper.
#![deny(unsafe_code)]

pub mod attempt;
pub mod commit;
pub mod config;
pub mod container;
pub mod engine;
pub mod failover;
pub mod filter;
pub mod http;
pub mod keyfile;
pub mod mcp;
pub mod pairing;
pub mod record;
pub mod scope;
pub mod scripts;
pub mod spend;
pub mod status;
pub mod store;
pub mod stream;
pub mod worktree;

pub mod claude;
pub mod settings;

pub mod brief;
pub mod result;
pub mod run;

pub mod setup;
pub mod terms;
