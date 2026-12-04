//! `anthology skills list|find|inspect|attach|detach [--json]`: skill packs (Claude Code
//! plugins) for the project in the current folder. A thin layer over
//! `anthology_runtime::packs::main`: one JSON object on stdout and the exit code it gives (0 done;
//! 1 `claude` failed or is missing, or nothing to detach; 2 usage; 3 confirmation needed).
//! The `claude` binary is `$CLAUDE_BIN` if set, else `claude` on PATH.

use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;

use anthology_core::Env;
use anthology_runtime::packs::{self, PackDeps};

use super::Output;

/// Runs `anthology skills …`; `args` are the arguments after `skills`. An argument that is not
/// UTF-8 is read lossily.
pub fn run(args: &[OsString], _stdin: &mut dyn Read) -> Output {
    let argv: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let (code, stdout, stderr) =
        packs::main(&argv, &Env::from_process(), &cwd, &PackDeps::default());
    Output {
        stdout: stdout.into_bytes(),
        stderr: stderr.into_bytes(),
        code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_subcommand_and_a_bad_pack_name_are_exit_2_json() {
        let mut none: &[u8] = b"";
        for bad in [&[][..], &["attach", "../x"], &["bogus"]] {
            let out = run(&args(bad), &mut none);
            assert_eq!(out.code, 2, "{bad:?}");
            let text = String::from_utf8(out.stdout).unwrap();
            assert!(text.starts_with("{\"error\": "), "{text}");
        }
    }
}
