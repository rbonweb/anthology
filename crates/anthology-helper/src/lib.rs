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

pub mod config;
pub mod http;
pub mod keyfile;
pub mod pairing;
pub mod scripts;
