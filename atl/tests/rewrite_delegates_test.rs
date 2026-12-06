//! Every delegate that hands a command to `atl rewrite` must end the option
//! list with `--` first. Without it, a command that reads as an option of
//! `atl rewrite` itself (`--help`, `-h`) is parsed by clap, which prints usage
//! text and exits 0, the "rewrite, allowed" answer, so the delegate runs the
//! usage text as the command (#5127).
mod common;

use std::path::Path;

/// Each delegate and the exact call it must make.
const DELEGATES: &[(&str, &str)] = &[
    (".claude/hooks/atl-rewrite.sh", r#"atl rewrite -- "$CMD""#),
    ("hooks/claude/atl-rewrite.sh", r#"atl rewrite -- "$CMD""#),
    ("hooks/cursor/atl-rewrite.sh", r#"atl rewrite -- "$CMD""#),
    (
        "hooks/hermes/atl-rewrite/__init__.py",
        r#"["atl", "rewrite", "--", command]"#,
    ),
    (
        "hooks/pi/atl.ts",
        r#"pi.exec("atl", ["rewrite", "--", cmd]"#,
    ),
    (
        "openclaw/index.ts",
        r#"execFileSync("atl", ["rewrite", "--", command]"#,
    ),
];

#[test]
fn every_rewrite_delegate_ends_options_before_the_command() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let missing: Vec<&str> = DELEGATES
        .iter()
        .filter(|(file, call)| {
            let source = std::fs::read_to_string(root.join(file))
                .unwrap_or_else(|err| panic!("read {file}: {err}"));
            !source.contains(call)
        })
        .map(|(file, _)| *file)
        .collect();
    assert!(
        missing.is_empty(),
        "these delegates call `atl rewrite` without `--` before the command: {missing:?}"
    );
}

/// The contract the delegates rely on: after `--`, an option-shaped command
/// is a command to look up, not a flag of `atl rewrite`, so it gets no
/// rewrite and no usage text.
#[test]
fn rewrite_after_double_dash_treats_an_option_as_the_command() {
    for command in ["--help", "-h"] {
        let output = common::atl_command()
            .args(["rewrite", "--", command])
            .output()
            .expect("run atl rewrite");
        assert_ne!(output.status.code(), Some(0), "{command}: {output:?}");
        assert!(output.stdout.is_empty(), "{command}: {output:?}");
    }
}
