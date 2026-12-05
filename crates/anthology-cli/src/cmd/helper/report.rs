//! `anthology helper report [--days N] [--json]`: what the helper did and used, from the record,
//! the spend store and the Go usage log. It only reads, it never calls the network, and it never
//! prints a key. The figures are built by `anthology_helper::report`.

use std::ffi::OsString;

use anthology_core::{Env, clock};
use anthology_helper::report::{build, render_json, render_text};

use crate::cmd::Output;

/// The period of a report without `--days`.
const DEFAULT_DAYS: u32 = 30;

pub fn run(args: &[OsString]) -> Output {
    run_with(args, &Env::from_process(), clock::now_epoch() as i64)
}

/// The command with its environment and its clock (epoch seconds) given.
fn run_with(args: &[OsString], env: &Env, now: i64) -> Output {
    let (days, json) = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => return Output::usage(&format!("helper report: {message}")),
    };
    let report = build(env, now, days);
    let text = if json {
        render_json(&report)
    } else {
        render_text(&report)
    };
    Output {
        stdout: text.into_bytes(),
        ..Output::default()
    }
}

/// `(days, json)`, or the usage message.
fn parse(args: &[OsString]) -> Result<(u32, bool), String> {
    use lexopt::prelude::*;
    let mut p = lexopt::Parser::from_args(args.iter().cloned());
    let (mut days, mut json) = (DEFAULT_DAYS, false);
    loop {
        let arg = match p.next() {
            Ok(Some(arg)) => arg,
            Ok(None) => return Ok((days, json)),
            Err(e) => return Err(e.to_string()),
        };
        match arg {
            Long("json") => json = true,
            Long("days") => {
                let raw = p
                    .value()
                    .map_err(|_| "--days needs a number of days".to_string())?;
                days = raw
                    .to_str()
                    .and_then(|s| s.parse::<u32>().ok())
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| "--days needs a whole number of 1 or more".to_string())?;
            }
            other => return Err(format!("unexpected argument: {}", other.unexpected())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_796_428_800;

    fn call(args: &[&str], home: &std::path::Path) -> Output {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let env = Env::default().with("CLAUDE_CONFIG_DIR", home.to_str().unwrap());
        run_with(&args, &env, NOW)
    }

    fn stdout(out: &Output) -> String {
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    fn with_no_flags_it_reports_the_last_30_days() {
        let dir = tempfile::tempdir().unwrap();
        let out = call(&[], dir.path());
        assert_eq!(out.code, 0);
        assert!(out.stderr.is_empty());
        assert!(stdout(&out).starts_with("Helper report: the last 30 days\n"));
    }

    #[test]
    fn days_and_json_set_the_period_and_the_format() {
        let dir = tempfile::tempdir().unwrap();
        let out = call(&["--days", "7", "--json"], dir.path());
        assert_eq!(out.code, 0);
        let text = stdout(&out);
        let v = anthology_pycompat::json::loads(&text).unwrap();
        let days = v
            .as_object()
            .and_then(|o| o.get("days"))
            .and_then(|d| d.as_i64());
        assert_eq!(days, Some(7), "{text}");
    }

    #[test]
    fn a_bad_flag_or_number_is_a_usage_error() {
        let dir = tempfile::tempdir().unwrap();
        for args in [
            &["--days"][..],
            &["--days", "0"],
            &["--days", "many"],
            &["--days", "-3"],
            &["--weeks", "2"],
            &["now"],
        ] {
            let out = call(args, dir.path());
            assert_eq!(out.code, 2, "{args:?}");
            assert!(out.stdout.is_empty(), "{args:?}");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(
                err.starts_with("anthology: helper report: "),
                "{args:?}: {err}"
            );
        }
    }
}
