//! `anthology helper report`: filled by its own task.

use std::ffi::OsString;

use crate::cmd::Output;

pub fn run(_args: &[OsString]) -> Output {
    Output::not_ported("helper report")
}
