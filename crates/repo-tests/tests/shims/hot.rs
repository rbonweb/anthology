//! The hot path every hook call takes once the binary is installed (performance.md, 2026-12-02):
//! `lib.sh` is read once per call, not tried in a subshell first; the platform comes from the
//! `<ah>/bin/.target` stamp a session start writes, so `uname` does not run on every tool call.
//! What fails closed stays closed: a `lib.sh` that ends the shell while it loads is a block in the
//! guard and a 127 in the wrapper, and a stamp that is not one of the four targets is not used.

use anthology_testkit::bs::{self, Sandbox};

use super::common::*;

const SLOP_GATE: &str = "plugins/anthology/hooks/slop-gate.sh";
const PRIVACY: &str = "plugins/anthology/hooks/commit-privacy.sh";

const WRITE: &[u8] = br#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"/r/a.md","content":"x"}}"#;
const COMMIT: &[u8] = br#"{"session_id":"s1","hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git commit -m \"fix\""}}"#;

/// A sandbox with an allowing fake binary installed and both lib.sh copies counting their
/// loads into `<root>/loads` (one `x` per load).
fn counting() -> (Sandbox, std::path::PathBuf) {
    let mut sb = sandbox();
    sb.install(&fake(V, ALLOW), 0o755);
    let log = sb.root.join("loads");
    patch_lib(&sb, "printf x >>\"$BS_LOADS\"");
    sb.set_env("BS_LOADS", log.clone());
    (sb, log)
}

fn loads(log: &std::path::Path) -> String {
    std::fs::read_to_string(log).unwrap_or_default()
}

#[test]
fn every_hook_loads_lib_sh_once_per_call() {
    each_shell("lib.sh loads", |sh| {
        let cases: [(&str, &[&str], &[u8]); 5] = [
            (GUARD, &[], BASH),
            (SLOP_GATE, &[], WRITE),
            (PRIVACY, &[], COMMIT),
            (SESSION, &[], b"{}"),
            (WRAP, &["--version"], b""),
        ];
        for (script, args, stdin) in cases {
            let (sb, log) = counting();
            let run = sb.run(sh, script, args, stdin);
            let c = format!("{sh:?} {script}");
            assert!(!run.timed_out, "{c}: timed out");
            assert_eq!(run.code, Some(0), "{c}: exit; stderr {}", run.err());
            assert_eq!(loads(&log), "x", "{c}: lib.sh loads");
        }
    });
}

/// A lib.sh that ends the shell while it loads (an `exit` at its top level) used to pass the
/// subshell trial and then end the hook with its own status, an allow for `exit 0`.
#[test]
fn a_lib_sh_that_exits_while_loading_still_fails_closed() {
    each_shell("lib.sh exits", |sh| {
        for code in ["0", "1", "2"] {
            let c = format!("{sh:?} exit {code}");
            let sb = sandbox();
            sb.install(&fake(V, ALLOW), 0o755);
            patch_lib(&sb, &format!("exit {code}"));
            assert_block(&guard(&sb, sh, BASH), FALLBACK, &format!("{c} guard Bash"));
            assert_block(&guard(&sb, sh, READ), FALLBACK, &format!("{c} guard Read"));
            // The wrapper says it could not load, and exits 127.
            let run = sb.run(sh, WRAP, &["--version"], b"");
            assert_eq!(run.code, Some(127), "{c} wrapper: {}", run.err());
            assert_eq!(
                run.err(),
                format!(
                    "{}\n",
                    wrapper_failed("anthology", "hooks/lib.sh did not load")
                ),
                "{c} wrapper"
            );
            assert!(run.stdout.is_empty(), "{c} wrapper stdout {:?}", run.out());
            // Session start prints its one incomplete line.
            let run = sb.run(sh, SESSION, &[], b"{}");
            assert_eq!(run.code, Some(0), "{c} session: {}", run.err());
            assert_eq!(
                run.out(),
                format!("{}\n", incomplete("hooks/lib.sh did not load")),
                "{c} session"
            );
            // The fail-open hooks still allow, with no output.
            assert_allowed(&sb.run(sh, SLOP_GATE, &[], WRITE), &format!("{c} slop"));
            assert_allowed(&sb.run(sh, PRIVACY, &[], COMMIT), &format!("{c} privacy"));
        }
    });
}

/// A `uname` that records it ran and names a platform with no binary.
fn counted_uname(sb: &Sandbox) -> (std::ffi::OsString, std::path::PathBuf) {
    let ran = sb.root.join("uname-ran");
    let stub = format!(
        "#!/bin/sh\nprintf x >>'{}'\ncase $1 in -s) echo Plan9 ;; -m) echo mips ;; *) echo Plan9 ;; esac\n",
        ran.display()
    );
    (sb.path_with(&["uname"], &[("uname", &stub)]), ran)
}

#[test]
fn session_start_stamps_the_platform_and_hook_calls_use_it() {
    each_shell("platform stamp", |sh| {
        let c = format!("{sh:?}");
        let sb = sandbox();
        sb.install(&fake(V, ALLOW), 0o755);
        let run = boot(&sb, sh, &["session", "--plugin", "guardrails", "--quiet"]);
        assert_status(&run, "status=present", &c);
        let stamp = sb.bindir().join(".target");
        assert_eq!(
            std::fs::read_to_string(&stamp).ok(),
            Some(format!("{}\n", bs::host_target().triple())),
            "{c}: the stamp"
        );
        // A tool call takes the platform from the stamp: uname does not run.
        let (path, ran) = counted_uname(&sb);
        assert_allowed(&guard_path(&sb, sh, BASH, path), &c);
        assert!(!ran.exists(), "{c}: uname ran");
        // The anthology plugin's session start writes it too.
        std::fs::remove_file(&stamp).unwrap();
        let run = sb.run(sh, SESSION, &[], b"{}");
        assert_eq!(run.code, Some(0), "{c}: session start");
        assert!(stamp.is_file(), "{c}: no stamp after session-start.sh");
        // An unchanged stamp is not rewritten.
        age(&stamp, 600);
        let before = mtime(&stamp);
        let run = boot(&sb, sh, &["session", "--plugin", "guardrails", "--quiet"]);
        assert_status(&run, "status=present", &c);
        assert_eq!(mtime(&stamp), before, "{c}: the stamp was rewritten");
    });
}

#[test]
fn a_stamp_that_is_not_a_known_target_is_not_used() {
    each_shell("bad platform stamp", |sh| {
        for (name, text) in [
            ("garbage", "garbage\n"),
            ("other text", "aarch64-apple-darwinx\n"),
            ("no newline", "x86_64-unknown-linux-musl"),
            ("empty", ""),
        ] {
            let c = format!("{sh:?} {name}");
            let sb = sandbox();
            sb.install(&fake(V, ALLOW), 0o755);
            std::fs::write(sb.bindir().join(".target"), text).unwrap();
            let (path, ran) = counted_uname(&sb);
            assert_block(
                &guard_path(&sb, sh, BASH, path),
                &unsupported("Plan9", "mips"),
                &c,
            );
            assert!(ran.exists(), "{c}: uname did not run");
        }
        // A link is not followed, even to a valid stamp.
        let c = format!("{sh:?} link");
        let sb = sandbox();
        sb.install(&fake(V, ALLOW), 0o755);
        let real = sb.root.join("real-target");
        std::fs::write(&real, format!("{}\n", bs::host_target().triple())).unwrap();
        std::os::unix::fs::symlink(&real, sb.bindir().join(".target")).unwrap();
        let (path, _ran) = counted_uname(&sb);
        assert_block(
            &guard_path(&sb, sh, BASH, path),
            &unsupported("Plan9", "mips"),
            &c,
        );
    });
}

/// The stamp only skips uname: a lock that is not valid still blocks, and a binary that is not
/// installed is still missing.
#[test]
fn a_valid_stamp_keeps_the_lock_and_install_checks() {
    each_shell("stamp keeps checks", |sh| {
        let c = format!("{sh:?}");
        let sb = sandbox();
        sb.install(&fake(V, ALLOW), 0o755);
        std::fs::write(
            sb.bindir().join(".target"),
            format!("{}\n", bs::host_target().triple()),
        )
        .unwrap();
        let good = sb.release.lock_text();
        sb.write_lock(&good.replacen("0.1.0", "0.1\u{0}.0", 1));
        assert_block(&guard(&sb, sh, BASH), &lock_invalid(), &format!("{c} nul"));
        sb.write_lock(&good);
        assert_allowed(&guard(&sb, sh, BASH), &format!("{c} good"));
        std::fs::remove_file(sb.vdir().join(".sha256")).unwrap();
        let mut sb = sb;
        sb.set_env("ANTHOLOGY_GUARD_NO_FETCH", "1");
        assert_block(
            &guard(&sb, sh, BASH),
            &not_installed(&sb, "not attempted"),
            &format!("{c} missing"),
        );
    });
}
