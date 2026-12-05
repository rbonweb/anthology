//! `anthology helper run|connections|setup|report`: dispatch only. Each subcommand lives in
//! `cmd/helper/<sub>.rs` and its task fills only that file, the lane pattern `cmd/mod.rs`
//! describes. Until then a subcommand exits 70 with `anthology: helper <sub> is not ported yet`.

use std::ffi::OsString;
use std::io::Read;

use super::Output;

pub mod connections;
pub mod report;
pub mod run;
pub mod setup;

const SUBS: [&str; 4] = ["run", "connections", "setup", "report"];

/// Runs `anthology helper …`; `args` are the arguments after `helper`.
pub fn run(args: &[OsString], _stdin: &mut dyn Read) -> Output {
    let rest = args.get(1..).unwrap_or_default();
    match args.first().and_then(|a| a.to_str()) {
        Some("run") => run::run(rest),
        Some("connections") => connections::run(rest),
        Some("setup") => setup::run(rest),
        Some("report") => report::run(rest),
        Some(other) => Output::usage(&format!("unknown command: helper {other}")),
        None => Output::usage(&format!("helper needs one of: {}", SUBS.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(args: &[&str]) -> Output {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        run(&args, &mut std::io::empty())
    }

    #[test]
    fn each_subcommand_that_is_not_ported_reaches_its_own_stub() {
        for sub in ["connections", "setup", "report"] {
            let out = call(&[sub]);
            assert_eq!(out.code, 70, "{sub}");
            assert_eq!(
                String::from_utf8_lossy(&out.stderr),
                format!("anthology: helper {sub} is not ported yet\n"),
                "{sub}"
            );
        }
    }

    #[test]
    fn a_missing_or_unknown_subcommand_is_a_usage_error() {
        let out = call(&[]);
        assert_eq!(out.code, 2);
        assert!(
            String::from_utf8_lossy(&out.stderr)
                .starts_with("anthology: helper needs one of: run, connections, setup, report\n")
        );
        let out = call(&["nope"]);
        assert_eq!(out.code, 2);
        assert!(
            String::from_utf8_lossy(&out.stderr)
                .starts_with("anthology: unknown command: helper nope\n")
        );
    }
}
