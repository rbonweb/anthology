//! Acceptance 7 (the bin/ wrappers) and 8 (session-start.sh: one JSON line, the downloaded
//! flag, GC-7's incomplete message).

use anthology_pycompat::json;
use anthology_testkit::bs;

use super::common::*;

#[test]
fn the_wrappers_exec_the_installed_binary_and_follow_symlinks() {
    each_shell("wrappers", |sh| {
        let sb = sandbox();
        sb.install(&fake(V, ALLOW), 0o755);
        let run = sb.run(sh, WRAP, &["setup", "apply", "a b"], b"");
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "args:setup apply a b|atl=1\n".into()),
            "{sh:?}: {}",
            run.err()
        );
        let run = sb.run(sh, WRAP_MEM, &["search", "x"], b"");
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "args:mem search x|atl=1\n".into()),
            "{sh:?}"
        );
        // Through an absolute symlink, then a relative symlink to that symlink.
        let links = sb.root.join("links");
        let deeper = links.join("deeper");
        std::fs::create_dir_all(&deeper).unwrap();
        std::os::unix::fs::symlink(sb.root.join(WRAP_MEM), links.join("anthology-mem")).unwrap();
        std::os::unix::fs::symlink("../anthology-mem", deeper.join("mem")).unwrap();
        for via in ["links/anthology-mem", "links/deeper/mem"] {
            let run = sb.run(sh, via, &["stale"], b"");
            assert_eq!(
                (run.code, run.out()),
                (Some(0), "args:mem stale|atl=1\n".into()),
                "{sh:?} {via}: {}",
                run.err()
            );
        }
        // CDPATH cannot confuse the root lookup.
        let mut spec = sb.spec(sh, "links/deeper/mem", &["x"], b"");
        spec.env.push(("CDPATH".into(), sb.root.clone().into()));
        let run = sb.run_spec(spec);
        assert_eq!(run.out(), "args:mem x|atl=1\n", "{sh:?} CDPATH");
    });
}

#[test]
fn the_wrappers_install_when_missing_and_exit_127_when_they_cannot() {
    each_shell("wrapper bootstrap", |sh| {
        let sb = sandbox();
        sb.seed();
        let run = sb.run(sh, WRAP, &["doctor"], b"");
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "args:doctor|atl=1\n".into()),
            "{sh:?}: {}",
            run.err()
        );
        assert_current(&sb, &fake(V, ALLOW), &format!("{sh:?}"));
        // Bootstrap failures: 127 and the GC-14 line.
        let sb = sandbox();
        let path = sb.path_with(DOWNLOADERS, &[]);
        let reason = no_downloader_reason(&sb.release.url());
        for (rel, name) in [(WRAP, "anthology"), (WRAP_MEM, "anthology-mem")] {
            std::fs::remove_file(sb.bindir().join(".attempt")).ok();
            let mut spec = sb.spec(sh, rel, &["x"], b"");
            spec.path = Some(path.clone());
            let run = sb.run_spec(spec);
            assert_eq!(run.code, Some(127), "{sh:?} {name}");
            assert!(run.stdout.is_empty());
            assert_eq!(
                run.err(),
                format!("{}\n", wrapper_failed(name, &reason)),
                "{sh:?} {name}"
            );
        }
        // An invalid lock, and a missing lib.sh.
        let sb = sandbox();
        sb.write_lock("{}\n");
        let run = sb.run(sh, WRAP, &[], b"");
        assert_eq!(
            (run.code, run.err()),
            (
                Some(127),
                format!("{}\n", wrapper_failed("anthology", R_LOCK))
            )
        );
        std::fs::remove_file(sb.root.join(A_LIB)).unwrap();
        let run = sb.run(sh, WRAP_MEM, &[], b"");
        assert_eq!(
            (run.code, run.err()),
            (
                Some(127),
                format!(
                    "{}\n",
                    wrapper_failed("anthology-mem", "hooks/lib.sh did not load")
                )
            )
        );
    });
}

/// Post-release P4: the permission mod calls `bin/anthology` inside a 10 s hook with
/// `ANTHOLOGY_NO_INSTALL=1`, so a missing binary must exit 127 at once: no download, no install
/// from the offline seed, no attempt marker. An installed binary still runs.
#[test]
fn anthology_no_install_stops_every_install_path_in_the_wrappers() {
    each_shell("no install", |sh| {
        for value in ["1", "yes"] {
            let sb = sandbox();
            sb.seed();
            for (rel, name) in [(WRAP, "anthology"), (WRAP_MEM, "anthology-mem")] {
                let mut spec = sb.spec(sh, rel, &["x"], b"");
                spec.env.push(("ANTHOLOGY_NO_INSTALL".into(), value.into()));
                let run = sb.run_spec(spec);
                assert_eq!(run.code, Some(127), "{sh:?} {name} {value}: {}", run.err());
                assert!(run.stdout.is_empty(), "{sh:?} {name}");
                assert_eq!(
                    run.err(),
                    format!("{}\n", wrapper_failed(name, "ANTHOLOGY_NO_INSTALL is set")),
                    "{sh:?} {name}"
                );
            }
            assert_not_installed(&sb, &format!("{sh:?} {value}"));
            assert!(
                !sb.bindir().join(".attempt").exists(),
                "{sh:?} {value}: an install was attempted"
            );
            // The test server runs only where the network cases do (it binds port 443).
            if anthology_testkit::bs::net_enabled() {
                assert_eq!(
                    anthology_testkit::bs::server().hits(&sb.release.url_path()),
                    0
                );
            }
            sb.install(&fake(V, ALLOW), 0o755);
            let mut spec = sb.spec(sh, WRAP, &["perm", "classify"], b"");
            spec.env.push(("ANTHOLOGY_NO_INSTALL".into(), value.into()));
            let run = sb.run_spec(spec);
            assert_eq!(
                (run.code, run.out()),
                (Some(0), "args:perm classify|atl=1\n".into()),
                "{sh:?} installed: {}",
                run.err()
            );
        }
    });
}

#[test]
fn session_start_sets_the_downloaded_flag_and_prints_one_line() {
    each_shell("session start", |sh| {
        let sb = sandbox();
        sb.seed();
        let input = br#"{"hook_event_name":"SessionStart","cwd":"/tmp"}"#;
        let run = sb.run(sh, SESSION, &[], input);
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "{\"systemMessage\":\"dl=1 t0=set\"}\n".into()),
            "{sh:?}: {}",
            run.err()
        );
        let run = sb.run(sh, SESSION, &[], input);
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "{\"systemMessage\":\"dl=0 t0=set\"}\n".into()),
            "{sh:?}"
        );
        assert!(
            !sb.bindir().join(".attempt").exists(),
            "{sh:?}: session mode"
        );
    });
}

/// Session audit 2, task I4. A compact or a resume re-attaches the skills the lead invoked as they
/// were when it first invoked them, which can be older than the installed plugin (a long session kept
/// a 14 KB copy of large-builds that lacked its newest rules). So in the main session the hook puts
/// one line first in the context: re-invoke the skills you use. The binary's JSON is otherwise left
/// as it is; the shell splices the line in, so a startup, a clear, a subagent and an empty context
/// (an embedded host) get exactly what the binary printed.
#[test]
fn session_start_after_a_compact_or_a_resume_asks_the_lead_to_reinvoke_its_skills() {
    const HINT: &str = "Anthology: this session was compacted or resumed, and a skill copy attached before that can be older than the installed plugin. Re-invoke the skills you were using (large-builds if you used it) before you rely on their rules.\\n\\n";
    let hook = |context: &str| {
        format!(
            "cat >/dev/null; printf '%s\\n' '{{\"hookSpecificOutput\": {{\"hookEventName\": \"SessionStart\", \"additionalContext\": \"{context}\"}}, \"systemMessage\": \"m\"}}'"
        )
    };
    each_shell("session start reinvoke", |sh| {
        let sb = bs::Sandbox::new(release_of(V, &fake_hook(V, ALLOW, &hook("GUIDE"))));
        sb.seed();
        let plain = "{\"hookSpecificOutput\": {\"hookEventName\": \"SessionStart\", \"additionalContext\": \"GUIDE\"}, \"systemMessage\": \"m\"}\n";
        let hinted = format!(
            "{{\"hookSpecificOutput\": {{\"hookEventName\": \"SessionStart\", \"additionalContext\": \"{HINT}GUIDE\"}}, \"systemMessage\": \"m\"}}\n"
        );
        // The hook input as Claude Code writes it, and with spaces after the colons.
        for input in [
            r#"{"hook_event_name":"SessionStart","source":"compact","cwd":"/w"}"#,
            r#"{"hook_event_name": "SessionStart", "source": "resume", "cwd": "/w"}"#,
            r#"{"hook_event_name":"SessionStart","source":"compact","agent_id":null}"#,
            r#"{"source":"compact","agent_id":""}"#,
        ] {
            let run = sb.run(sh, SESSION, &[], input.as_bytes());
            assert_eq!(
                (run.code, run.out()),
                (Some(0), hinted.clone()),
                "{sh:?} {input}: {}",
                run.err()
            );
            // the hint is JSON-safe: the one line still parses
            assert!(
                json::loads(run.out().trim_end()).is_ok(),
                "{sh:?} {input}: not JSON"
            );
        }
        // A startup, a clear, no source, a subagent after its own compact, and a source that only
        // appears inside another value: the binary's line, byte for byte.
        for input in [
            r#"{"hook_event_name":"SessionStart","source":"startup","cwd":"/w"}"#,
            r#"{"source":"clear"}"#,
            r#"{"cwd":"/w"}"#,
            "{}",
            r#"{"source":"compact","agent_id":"a1","cwd":"/w"}"#,
            r#"{"source": "resume", "agent_id": "a1"}"#,
            r#"{"source":"startup","cwd":"/w/\"source\":\"compact\""}"#,
            r#"{"source":"compacted"}"#,
        ] {
            let run = sb.run(sh, SESSION, &[], input.as_bytes());
            assert_eq!(
                (run.code, run.out()),
                (Some(0), plain.to_string()),
                "{sh:?} {input}: {}",
                run.err()
            );
        }
        // An embedded host gets an empty context (no guide): nothing is added to it.
        let sb = bs::Sandbox::new(release_of(V, &fake_hook(V, ALLOW, &hook(""))));
        sb.seed();
        let run = sb.run(sh, SESSION, &[], br#"{"source":"compact"}"#);
        let empty = "{\"hookSpecificOutput\": {\"hookEventName\": \"SessionStart\", \"additionalContext\": \"\"}, \"systemMessage\": \"m\"}\n";
        assert_eq!(
            (run.code, run.out()),
            (Some(0), empty.to_string()),
            "{sh:?} embedded: {}",
            run.err()
        );
        // A line that has no additionalContext (a failure message) is left alone too.
        let sb = bs::Sandbox::new(release_of(
            V,
            &fake_hook(
                V,
                ALLOW,
                "cat >/dev/null; printf '{\"systemMessage\":\"x\"}\\n'",
            ),
        ));
        sb.seed();
        let run = sb.run(sh, SESSION, &[], br#"{"source":"compact"}"#);
        assert_eq!(
            (run.code, run.out()),
            (Some(0), "{\"systemMessage\":\"x\"}\n".into()),
            "{sh:?} no context"
        );
    });
}

#[test]
fn session_start_passes_the_hook_input_and_reports_a_failed_binary() {
    each_shell("session start failures", |sh| {
        let mut sb = bs::Sandbox::new(release_of(
            V,
            &fake_hook(
                V,
                ALLOW,
                "cat >\"$BS_LOG\"; printf '{\"x\":1}\\n\\n\\n'; exit 0",
            ),
        ));
        let log = sb.root.join("in.log");
        sb.set_env("BS_LOG", log.clone());
        sb.seed();
        let input = b"{\"cwd\":\"/w\"}\n";
        let run = sb.run(sh, SESSION, &[], input);
        assert_eq!(run.out(), "{\"x\":1}\n", "{sh:?}: one line");
        assert_eq!(
            std::fs::read(&log).unwrap(),
            input,
            "{sh:?}: stdin reached it"
        );
        for (body, why) in [
            ("exit 3", "exit 3"),
            ("printf '{\"x\":1}\\n'; exit 4", "exit 4"),
            ("exit 0", "exit 0"),
            ("kill -9 $$", "exit 137"),
        ] {
            let sb = bs::Sandbox::new(release_of(V, &fake_hook(V, ALLOW, body)));
            sb.seed();
            let run = sb.run(sh, SESSION, &[], b"{}");
            assert_eq!(
                (run.code, run.out()),
                (Some(0), format!("{}\n", incomplete(why))),
                "{sh:?} {body}"
            );
        }
        // The bootstrap fails: the anthology systemMessage, no session start.
        let sb = sandbox();
        let mut spec = sb.spec(sh, SESSION, &[], b"{}");
        spec.path = Some(sb.path_with(DOWNLOADERS, &[]));
        let run = sb.run_spec(spec);
        assert_eq!(
            (run.code, run.out()),
            (
                Some(0),
                format!(
                    "{}\n",
                    sys_anthology(&no_downloader_reason(&sb.release.url()))
                )
            ),
            "{sh:?}"
        );
        // lib.sh missing.
        let sb = sandbox();
        std::fs::remove_file(sb.root.join(A_LIB)).unwrap();
        let run = sb.run(sh, SESSION, &[], b"{}");
        assert_eq!(
            (run.code, run.out()),
            (
                Some(0),
                format!("{}\n", incomplete("hooks/lib.sh did not load"))
            )
        );
    });
}
