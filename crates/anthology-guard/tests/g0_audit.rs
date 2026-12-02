//! Audit C (2026-12-02 session audit): command shapes that real sessions found blocked as "too complex"
//! (G0) while every part of them is harmless, each beside the dangerous look-alikes that must still block.
//!
//! 1. Many small brace groups in one quoted word (`printf '%s\n' '... servers-{dark,light}-{1440,1280}.png
//!    ...'`, a Python heredoc full of dict literals): G3 and G6 expand braces to find a protected path, and
//!    past 4096 expansions the check was too large to read. Each group lies inside one path component, so the
//!    expansions are read one component at a time (`Paths::expand_by_component`), which names a protected
//!    path exactly when the full expansion does.

#[path = "support/gd.rs"]
mod gd;

use anthology_guard::{Rule, Verdict, check};

use gd::{HOME, bash};

fn verdict(command: &str) -> Verdict {
    let (tool, input) = bash(command);
    check(&tool, &input, HOME)
}

#[track_caller]
fn assert_all(commands: &[String], want: Verdict) {
    let wrong: Vec<String> = commands
        .iter()
        .filter_map(|c| {
            let got = verdict(c);
            (got != want).then(|| format!("{c:?}: {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want {want:?}:\n{}", wrong.join("\n"));
}

/// `n` path components of two two-way brace groups each: 4^n expansions (7 of them pass the 4096 cap).
fn groups(n: usize) -> String {
    vec!["{a,b}-{c,d}"; n].join("/")
}

#[test]
fn many_small_brace_groups_inside_path_components_are_read_in_full() {
    let many = groups(7);
    assert_all(
        &[
            format!("printf '%s\\n' 'see docs/{many}.md'"),
            format!("printf '%s\\n' 'shots/servers-{{dark,light}}-{many}/{many}.png'"),
            format!("echo 'a/{many}/b/{many}' > notes.md"),
            // a script fed to an interpreter: its text is code, read the same way
            format!("python3 - <<'EOF'\nx = 'a/{many}'\nEOF"),
            format!("node -e 'const p = \"lib/{many}/x\"'"),
        ],
        Verdict::Allow,
    );
}

#[test]
fn a_protected_path_among_many_brace_groups_still_blocks() {
    let many = groups(7);
    // back up out of the seven components, to the home
    let up = "/..".repeat(7);
    // the profile is named only by a group past the many others: Python's 32 expansions never reach it,
    // the full expansion is too large, and the reading by component finds it
    assert_all(
        &[
            format!("printf '%s\\n' '~/{many}{up}/Library/Application Support/{{x,Google}}'"),
            format!("echo '~/Library/Application Support/{{Google,c}}/{many}'"),
            format!("echo '~/{many}{up}/.config/{{x,chromium}}/Default'"),
            format!("python3 - <<'EOF'\np = '~/{many}{up}/.config/{{x,google-chrome}}'\nEOF"),
            // the home's own components, spelled through groups
            format!("echo '/home/{{tester,x}}/{many}{up}/.config/chromium'"),
        ],
        Verdict::Block(Rule::G3),
    );
    // a group that holds a `/` spans components: still too large to check
    let slashed = "{a/b,c}".repeat(13);
    assert_all(
        &[format!("echo '~/{slashed}/x'")],
        Verdict::TooComplex,
    );
}
