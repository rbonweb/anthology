//! `hooks/subagent-start.sh`, the SubagentStart hook: it hands the hook input to
//! `anthology hook subagent-start` and prints the binary's stdout only when the binary exits 0 and
//! the output is a JSON object. In every other case, and always when the binary is not installed,
//! it prints nothing and exits 0, so a subagent starts normally. The script never installs the
//! binary (session start does).
//!
//! The binary here is a fake: a `#!/bin/sh` script that answers `--version` like the pinned
//! release and runs the case's body for `hook ...`.

use anthology_testkit::bs::{self, Release, Run, Sandbox, Shell};

const V: &str = "0.1.0";
const HOOK: &str = "plugins/anthology/hooks/subagent-start.sh";

/// What Claude Code sends when an agent starts; the fake binary may log it.
const INPUT: &[u8] = br#"{"session_id":"s1","hook_event_name":"SubagentStart","cwd":"/r","agent_type":"anthology:implementer","agent_id":"a1"}"#;

fn version_line() -> String {
    format!("anthology {V} ({})", bs::host_target().triple())
}

/// A fake binary whose `hook ...` runs `body`; everything else exits 0.
fn fake(body: &str) -> Vec<u8> {
    bs::fake_binary(&version_line(), "cat >/dev/null; exit 0", body)
}

fn release_of(binary: &[u8]) -> Release {
    Release::new(V, bs::release_archive(binary))
}

/// A sandbox pinned to a release of [`fake`], with that binary installed.
fn installed(body: &str) -> Sandbox {
    let bytes = fake(body);
    let sb = Sandbox::new(release_of(&bytes));
    sb.install(&bytes, 0o755);
    sb
}

fn each_shell(case: &str, mut f: impl FnMut(Shell)) {
    for sh in bs::shells(case) {
        f(sh);
    }
}

#[track_caller]
fn assert_silent(run: &Run, ctx: &str) {
    assert!(!run.timed_out, "{ctx}: timed out: {run:?}");
    assert_eq!(run.code, Some(0), "{ctx}: exit code; stderr {}", run.err());
    assert!(run.stderr.is_empty(), "{ctx}: stderr {:?}", run.err());
    assert!(run.stdout.is_empty(), "{ctx}: stdout {:?}", run.out());
}

#[test]
fn subagent_start_sh_is_silent_without_a_binary() {
    each_shell("subagent start, no binary", |sh| {
        let sb = Sandbox::new(release_of(&fake("exit 0")));
        let c = format!("{sh:?}");
        assert_silent(&sb.run(sh, HOOK, &[], INPUT), &c);
        // With the release archive in place as the offline seed, session start would install it:
        // this hook must not.
        sb.seed();
        assert_silent(&sb.run(sh, HOOK, &[], INPUT), &c);
        assert!(!sb.bin().exists(), "{c}: the binary was installed");
        assert!(!sb.vdir().join(".sha256").exists(), "{c}: install marker");
    });
}

#[test]
fn subagent_start_sh_is_silent_without_a_lib() {
    each_shell("subagent start, no lib.sh", |sh| {
        let sb = installed("cat >/dev/null; printf '{\"x\":1}\\n'");
        std::fs::remove_file(sb.plugin("anthology").join("hooks/lib.sh")).unwrap();
        assert_silent(&sb.run(sh, HOOK, &[], INPUT), &format!("{sh:?}"));
    });
}

#[test]
fn it_prints_the_binary_json_and_hands_over_stdin() {
    each_shell("subagent start, output", |sh| {
        let mut sb = installed(
            "cat >\"$BS_LOG\"; printf '{\"hookSpecificOutput\":{\"hookEventName\":\"SubagentStart\",\"additionalContext\":\"hi\"}}\\n'",
        );
        let log = sb.root.join("stdin.log");
        sb.set_env("BS_LOG", log.clone());
        let run = sb.run(sh, HOOK, &[], INPUT);
        let c = format!("{sh:?}");
        assert!(!run.timed_out, "{c}: {run:?}");
        assert_eq!(run.code, Some(0), "{c}: stderr {}", run.err());
        assert_eq!(
            run.out(),
            "{\"hookSpecificOutput\":{\"hookEventName\":\"SubagentStart\",\"additionalContext\":\"hi\"}}\n",
            "{c}"
        );
        assert_eq!(std::fs::read(&log).unwrap(), INPUT, "{c}: stdin");
    });
}

#[test]
fn it_calls_the_subagent_start_subcommand() {
    each_shell("subagent start, argv", |sh| {
        let sb = installed("printf '{\"args\":\"%s\"}\\n' \"$*\"; cat >/dev/null");
        let run = sb.run(sh, HOOK, &[], INPUT);
        assert_eq!(
            run.out(),
            "{\"args\":\"hook subagent-start\"}\n",
            "{sh:?}"
        );
    });
}

#[test]
fn output_that_is_not_a_json_object_or_a_failing_exit_is_dropped() {
    each_shell("subagent start, bad output", |sh| {
        for body in [
            "cat >/dev/null; printf 'not json\\n'",
            "cat >/dev/null; printf '[1]\\n'",
            "cat >/dev/null; printf '{\"x\":1}\\n'; exit 1",
            "cat >/dev/null; printf '{\"x\":1}\\n'; exit 3",
            "cat >/dev/null; exit 0",
        ] {
            let sb = installed(body);
            assert_silent(&sb.run(sh, HOOK, &[], INPUT), &format!("{sh:?}: {body}"));
        }
    });
}
