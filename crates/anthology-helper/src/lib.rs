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
#![deny(unsafe_code)]

pub mod config;
pub mod filter;
pub mod mcp;
pub mod pairing;
pub mod record;
pub mod spend;
pub mod status;
pub mod store;
