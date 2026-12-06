//! End-to-end coverage of the hook decision entry points.
//!
//! `atl rewrite`'s exit-code protocol is a public contract consumed entirely
//! outside this crate -- `hooks/hermes/atl-rewrite/__init__.py`,
//! `hooks/opencode/atl.ts`, `hooks/pi/atl.ts` and `openclaw/index.ts` all
//! branch on it -- and `rewrite_cmd`'s in-module `exit_code_protocol` asserts
//! against a hand-copied `expected_exit_code()` table without ever calling
//! `run()`. These tests spawn the real binary in a sandboxed
//! HOME/CLAUDE_CONFIG_DIR and pin the actual `(exit code, stdout)` pairs,
//! including the #1155 invariant that a `Default` verdict exits 3 and never 0.

use std::path::PathBuf;
use tempfile::TempDir;

mod common;

/// An isolated machine: no developer settings, no user atl config, no real HOME.
struct Sandbox {
    _root: TempDir,
    home: PathBuf,
    claude_home: PathBuf,
    project: PathBuf,
}

impl Sandbox {
    /// Build a sandbox whose project-level `.claude/settings.json` carries
    /// exactly the given rules, and nothing else anywhere.
    fn with_rules(deny: &[&str], ask: &[&str], allow: &[&str]) -> Self {
        let root = TempDir::new().expect("tempdir");
        let home = root.path().join("home");
        let claude_home = root.path().join("claude-home");
        let project = root.path().join("project");
        std::fs::create_dir_all(home.join(".config")).expect("mkdir home config");
        std::fs::create_dir_all(&claude_home).expect("mkdir claude home");
        std::fs::create_dir_all(project.join(".claude")).expect("mkdir project claude");
        // A tee artefact plus an existing recall store: the recall path only
        // writes to a store that already exists.
        let tee = root.path().join("tee");
        std::fs::create_dir_all(&tee).expect("mkdir tee");
        std::fs::write(tee.join("1755590000_cargo-test.log"), "boom\n").expect("write tee log");
        std::fs::write(root.path().join("recall.db"), b"").expect("seed recall store");

        let quote = |rules: &[&str]| {
            rules
                .iter()
                .map(|r| format!("\"Bash({r})\""))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let settings = format!(
            r#"{{"permissions": {{"deny": [{}], "ask": [{}], "allow": [{}]}}}}"#,
            quote(deny),
            quote(ask),
            quote(allow)
        );
        std::fs::write(project.join(".claude/settings.json"), settings).expect("write settings");

        Self {
            _root: root,
            home,
            claude_home,
            project,
        }
    }

    /// A sandbox with no permission rules at all — every command lands on the
    /// `Default` verdict.
    fn bare() -> Self {
        Self::with_rules(&[], &[], &[])
    }

    /// Write atl's own `config.toml` where `dirs::config_dir()` resolves it
    /// under this sandbox's HOME and XDG_CONFIG_HOME on Linux and macOS.
    #[cfg(unix)]
    fn write_config(&self, contents: &str) {
        for dir in [
            self.home.join(".config/atl"),
            self.home.join("Library/Application Support/atl"),
        ] {
            std::fs::create_dir_all(&dir).expect("mkdir atl config");
            std::fs::write(dir.join("config.toml"), contents).expect("write atl config");
        }
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        self.run_with_env(args, &[])
    }

    /// [`Sandbox::run`] with extra environment variables, for the knobs a
    /// delegate sets on the `atl rewrite` subprocess rather than in argv.
    fn run_with_env(&self, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
        let mut command = common::atl_command();
        for (key, value) in env {
            command.env(key, value);
        }
        let out = command
            .args(args)
            .current_dir(&self.project)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("CLAUDE_CONFIG_DIR", &self.claude_home)
            .env("ATL_DB_PATH", self.project.join("atl.db"))
            .env("ATL_TEE_DIR", self.tee_dir())
            .env("ATL_RECALL_DB", self.recall_db())
            .env("LC_ALL", "C")
            .output()
            .expect("spawn atl");
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        // A crash produces empty stdout too, which would let every "expect no
        // output" assertion below pass vacuously.
        assert!(
            !stderr.contains("panicked"),
            "atl panicked on {args:?}: {stderr}"
        );
        (
            out.status.code().expect("exit code"),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr,
        )
    }

    fn tee_dir(&self) -> PathBuf {
        self._root.path().join("tee")
    }

    fn recall_db(&self) -> PathBuf {
        self._root.path().join("recall.db")
    }

    fn tee_log(&self) -> String {
        self.tee_dir()
            .join("1755590000_cargo-test.log")
            .to_string_lossy()
            .into_owned()
    }

    /// Whether anything was written to the recall store. It is seeded empty, and
    /// the schema is only created when a recall is actually recorded.
    fn recorded_a_recall(&self) -> bool {
        std::fs::metadata(self.recall_db())
            .map(|m| m.len() > 0)
            .unwrap_or(false)
    }

    fn rewrite(&self, cmd: &str) -> (i32, String) {
        let (code, stdout, _) = self.run(&["rewrite", cmd]);
        (code, stdout)
    }

    /// `atl rewrite` as a delegate that announces which agent it speaks for.
    fn rewrite_as(&self, host: &str, cmd: &str) -> (i32, String) {
        let (code, stdout, _) = self.run_with_env(&["rewrite", cmd], &[("ATL_REWRITE_HOST", host)]);
        (code, stdout)
    }

    /// Run a shipped shell hook the way an agent does: the hook input on stdin
    /// and the built `atl` first on PATH. It runs in the environment
    /// `isolate_atl` gives a child, so of what the developer's shell exports it
    /// gets only what every isolated child keeps, never a `BASH_ENV`, another
    /// `atl`, an audit or data directory; config, data and cache all live in
    /// this sandbox, and temporary files go to `TMPDIR` as they do for any
    /// child. The `env` entries are set last, so they replace any of the
    /// variables above, `PATH` included.
    #[cfg(unix)]
    fn run_hook(&self, hook: &str, cmd: &str, env: &[(&str, &str)]) -> (i32, String, String) {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        // Only the binary's path is taken from this command: the hook gets an
        // isolated environment of its own, and the variables below keep its
        // data in the sandbox.
        let atl = common::atl_command();
        let atl_dir = std::path::Path::new(atl.get_program())
            .parent()
            .expect("atl binary has a parent directory")
            .to_path_buf();
        // The built atl first, then the caller's PATH for bash, jq and coreutils.
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(atl_dir).chain(std::env::split_paths(&inherited)))
                .expect("PATH entries join");
        let input = self.project.join("hook-input.json");
        std::fs::write(
            &input,
            serde_json::json!({
                "tool_name": "Bash",
                "tool_input": { "command": cmd },
            })
            .to_string(),
        )
        .expect("write hook input");
        let mut command = std::process::Command::new("bash");
        common::isolate_atl(&mut command);
        command
            .arg(root.join(hook))
            .current_dir(&self.project)
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("XDG_DATA_HOME", self.home.join(".local/share"))
            .env("XDG_CACHE_HOME", self.home.join(".cache"))
            .env("CLAUDE_CONFIG_DIR", &self.claude_home)
            .env("ATL_DB_PATH", self.project.join("atl.db"))
            .env("ATL_TEE_DIR", self.tee_dir())
            .env("ATL_RECALL_DB", self.recall_db())
            .env("LC_ALL", "C");
        for (key, value) in env {
            command.env(key, value);
        }
        let out = command
            .stdin(std::fs::File::open(&input).expect("open hook input"))
            .output()
            .expect("run hook");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }
}

impl Sandbox {
    /// Feed a Claude PreToolUse payload to the in-process hook and return stdout.
    fn hook_claude(&self, cmd: &str) -> String {
        use std::io::Write;
        use std::process::Stdio;
        let payload = serde_json::json!({
            "tool_name": "Bash",
            "tool_input": { "command": cmd },
        })
        .to_string();
        let mut child = common::atl_command()
            .args(["hook", "claude"])
            .current_dir(&self.project)
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", self.home.join(".config"))
            .env("CLAUDE_CONFIG_DIR", &self.claude_home)
            .env("ATL_DB_PATH", self.project.join("atl.db"))
            .env("ATL_TEE_DIR", self.tee_dir())
            .env("ATL_RECALL_DB", self.recall_db())
            .env("LC_ALL", "C")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn atl hook claude");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(payload.as_bytes())
            .expect("write payload");
        let out = child.wait_with_output().expect("wait atl");
        // The hook protocol requires exit 0 whatever it decides; without this a
        // crash is indistinguishable from a deliberate defer, and every
        // `assert_eq!(..., None)` below would pass vacuously.
        assert_eq!(
            out.status.code(),
            Some(0),
            "atl hook claude exited non-zero for {cmd:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The command the in-process hook would substitute, or `None` when it defers.
    fn hook_claude_rewrite(&self, cmd: &str) -> Option<String> {
        let stdout = self.hook_claude(cmd);
        if stdout.trim().is_empty() {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(&stdout).expect("hook emitted valid JSON");
        v.pointer("/hookSpecificOutput/updatedInput/command")
            .and_then(|c| c.as_str())
            .map(str::to_owned)
    }
}

/// `atl rewrite`'s four documented exit codes, against real permission rules.
///
/// The table in `rewrite_cmd`'s doc comment is the contract every delegate
/// branches on; this is the only place it is checked end to end.
mod rewrite_exit_codes {
    use super::Sandbox;

    #[test]
    fn allow_rule_exits_zero_with_the_rewrite() {
        let sb = Sandbox::with_rules(&[], &[], &["git status"]);
        assert_eq!(sb.rewrite("git status"), (0, "atl git status".into()));
    }

    #[test]
    fn ask_rule_exits_three_with_the_rewrite() {
        let sb = Sandbox::with_rules(&[], &["git status"], &[]);
        assert_eq!(sb.rewrite("git status"), (3, "atl git status".into()));
    }

    #[test]
    fn deny_rule_exits_two_and_says_nothing() {
        let sb = Sandbox::with_rules(&["git status"], &[], &[]);
        assert_eq!(sb.rewrite("git status"), (2, String::new()));
    }

    /// A deny rule matching *any* segment denies the whole chain (#1213).
    #[test]
    fn deny_rule_on_one_segment_denies_the_compound() {
        let sb = Sandbox::with_rules(&["rm -rf *"], &[], &[]);
        assert_eq!(
            sb.rewrite("git status && rm -rf /tmp/x"),
            (2, String::new())
        );
    }

    #[test]
    fn unknown_command_exits_one_and_says_nothing() {
        let sb = Sandbox::bare();
        assert_eq!(sb.rewrite("htop"), (1, String::new()));
    }

    /// SECURITY (#1155): with no rule matching, the verdict is `Default`, and
    /// `Default` must exit 3 (ask) — never 0. Exit 0 tells the hook it may
    /// auto-allow, so mapping `Default` there would auto-approve every
    /// rewritable command on a machine with no permission rules at all.
    #[test]
    fn default_verdict_exits_three_never_zero() {
        let sb = Sandbox::bare();
        let (code, stdout) = sb.rewrite("git status");
        assert_eq!(code, 3, "Default verdict must exit 3 (ask), not 0 (allow)");
        assert_eq!(stdout, "atl git status");
    }

    #[test]
    fn compound_command_rewrites_every_segment() {
        let sb = Sandbox::bare();
        assert_eq!(
            sb.rewrite("git status && cargo test"),
            (3, "atl git status && atl cargo test".into())
        );
    }

    /// A file-descriptor dup is not a file target, so the rewrite still happens.
    #[test]
    fn fd_dup_redirect_still_rewrites() {
        let sb = Sandbox::bare();
        assert_eq!(
            sb.rewrite("git status 2>&1"),
            (3, "atl git status 2>&1".into())
        );
    }

    /// Constructs the permission gate cannot decompose are never rewritten,
    /// so a hidden command can't ride along inside an approved rewrite.
    #[test]
    fn unattestable_constructs_pass_through() {
        let sb = Sandbox::bare();
        for cmd in [
            "git status $(rm -rf /tmp/x)",
            "git status `rm -rf /tmp/x`",
            "git log > /tmp/out.txt",
        ] {
            assert_eq!(sb.rewrite(cmd), (1, String::new()), "cmd: {cmd}");
        }
    }

    #[test]
    fn heredoc_passes_through() {
        let sb = Sandbox::bare();
        assert_eq!(sb.rewrite("cat <<EOF"), (1, String::new()));
        assert_eq!(sb.rewrite("git status <<EOF"), (1, String::new()));
    }
}

/// Reading back a tee artefact records a recall, and a denied command does not.
///
/// Both entry points perform that bookkeeping themselves rather than through the
/// shared decision, because the `atl hook check` diagnostic must not write
/// counters that `atl gain` reports. Two hand-written copies of one rule is
/// exactly what drifts, and nothing else asserts it.
mod recall_tracking {
    use super::Sandbox;

    #[test]
    fn rewrite_records_a_tee_read_unless_denied() {
        let sb = Sandbox::bare();
        assert!(!sb.recorded_a_recall(), "store starts empty");
        sb.rewrite(&format!("tail -n +52 {}", sb.tee_log()));
        assert!(
            sb.recorded_a_recall(),
            "reading a tee artefact records a recall"
        );

        let denied = Sandbox::with_rules(&["tail *"], &[], &[]);
        let (code, _) = denied.rewrite(&format!("tail -n +52 {}", denied.tee_log()));
        assert_eq!(code, 2, "the deny rule must match, or this proves nothing");
        assert!(
            !denied.recorded_a_recall(),
            "a denied command must not record a recall"
        );
    }

    #[test]
    fn hook_records_a_tee_read_unless_denied() {
        let sb = Sandbox::bare();
        sb.hook_claude(&format!("tail -n +52 {}", sb.tee_log()));
        assert!(sb.recorded_a_recall(), "the hook path records a recall too");

        let denied = Sandbox::with_rules(&["tail *"], &[], &[]);
        denied.hook_claude(&format!("tail -n +52 {}", denied.tee_log()));
        assert!(
            !denied.recorded_a_recall(),
            "a denied command must not record a recall"
        );
    }

    /// A command that reads nothing from the tee directory records nothing.
    #[test]
    fn unrelated_command_records_nothing() {
        let sb = Sandbox::bare();
        sb.rewrite("git status");
        assert!(!sb.recorded_a_recall());
    }
}

/// The two decision paths, side by side on one corpus.
///
/// `atl rewrite` (subprocess path) and `atl hook claude` (in-process path)
/// answer the same question for the same command. Asserting both against one
/// corpus keeps a change to either from silently moving them apart.
///
/// Follows the shape of `registry.rs`'s `segmenter_consistency` module.
mod decision_consistency {
    use super::Sandbox;

    /// Everything the two paths already agree on: the rewrite is identical
    /// where one happens, and both stay silent where it doesn't.
    #[test]
    fn both_paths_agree_on_the_corpus() {
        // The user allows everything, so the hook rewrites (ATL never widens
        // permissions: with no allow rule and no proof it leaves a command alone).
        let sb = Sandbox::with_rules(&[], &[], &["*"]);
        let cases: [(&str, Option<&str>); 10] = [
            ("git status", Some("atl git status")),
            (
                "git status && cargo test",
                Some("atl git status && atl cargo test"),
            ),
            ("git status 2>&1", Some("atl git status 2>&1")),
            ("git log | cat", Some("atl git log | cat")),
            ("git log | head", None),
            ("htop", None),
            ("git status $(rm -rf /tmp/x)", None),
            ("git status `rm -rf /tmp/x`", None),
            ("git log > /tmp/out.txt", None),
            ("cat <<EOF", None),
        ];

        for (cmd, expected) in cases {
            let (code, stdout) = sb.rewrite(cmd);
            let via_rewrite = match code {
                0 | 3 => Some(stdout),
                _ => None,
            };
            let via_hook = sb.hook_claude_rewrite(cmd);
            assert_eq!(
                via_rewrite.as_deref(),
                expected,
                "atl rewrite disagreed with the pinned corpus for: {cmd}"
            );
            assert_eq!(
                via_hook.as_deref(),
                expected,
                "atl hook claude disagreed with the pinned corpus for: {cmd}"
            );
        }
    }

    /// The one place the two paths differ.
    ///
    /// A command that is already ATL-prefixed rewrites to itself. Every hook
    /// discards that; `atl rewrite` reports it, exiting 3 with the command
    /// unchanged on stdout. The plugins that shell out to it gate on
    /// `rewritten != command` for exactly this reason.
    #[test]
    fn identity_rewrite_is_where_the_paths_diverge() {
        let sb = Sandbox::bare();

        // Subprocess path: reported as an ask-rewrite, output identical to input.
        assert_eq!(
            sb.rewrite("atl git status"),
            (3, "atl git status".into()),
            "atl rewrite reports the no-op rewrite"
        );

        // In-process path: nothing to say (the user's own rule covers the line, so
        // the hook has no ask of its own either).
        let allowing = Sandbox::with_rules(&[], &[], &["git status"]);
        assert_eq!(
            allowing.hook_claude_rewrite("atl git status"),
            None,
            "atl hook claude defers on the no-op rewrite"
        );
    }
}

/// `atl hook check` answers the same question the hooks answer.
///
/// A diagnostic that reported a rewrite the hooks refuse to apply would be
/// worse than none, so it routes through the shared decision and is pinned
/// here against the hooks themselves.
mod hook_check {
    use super::Sandbox;

    #[test]
    fn reports_the_rewrite_for_a_plain_command() {
        let sb = Sandbox::bare();
        let (code, stdout, _) = sb.run(&["hook", "check", "git status"]);
        assert_eq!((code, stdout.trim()), (0, "atl git status"));
    }

    #[test]
    fn exits_one_for_an_unknown_command() {
        let sb = Sandbox::bare();
        let (code, stdout, _) = sb.run(&["hook", "check", "htop"]);
        assert_eq!((code, stdout.trim()), (1, ""));
    }

    /// Both hook paths refuse these, so the diagnostic must refuse them too.
    #[test]
    fn agrees_with_the_hooks_on_what_is_never_rewritten() {
        let sb = Sandbox::bare();

        for cmd in [
            "git status $(rm -rf /tmp/x)",
            "git log > /tmp/out.txt",
            "cat <<EOF",
        ] {
            let (code, stdout, _) = sb.run(&["hook", "check", cmd]);
            assert_eq!((code, stdout.trim()), (1, ""), "hook check on: {cmd}");
            assert_eq!(sb.hook_claude_rewrite(cmd), None, "hook claude on: {cmd}");
            assert_eq!(sb.rewrite(cmd).0, 1, "atl rewrite on: {cmd}");
        }
    }

    /// Claude Code's hook reads a shell wrapper behind a configured
    /// transparent prefix the way the rewrite reaches it: a script holding a
    /// denied command is left alone (a defer) by the hook and by `hook check`,
    /// while an allowed one is rewritten through the prefix.
    #[cfg(unix)]
    #[test]
    fn claude_hook_defers_a_denied_script_behind_a_configured_transparent_prefix() {
        // The control, without a deny rule (with one, anthology's gate rewrites only
        // into a plain `atl` line): the prefix is read, or nothing below is reached.
        let control = Sandbox::with_rules(&[], &[], &["*"]);
        control.write_config("[hooks]\ntransparent_prefixes = [\"mywrap\"]\n");
        assert_eq!(
            control
                .hook_claude_rewrite("mywrap bash -c 'git status'")
                .as_deref(),
            Some("mywrap bash -c 'atl git status'")
        );

        let sb = Sandbox::with_rules(&["git push:*"], &[], &["*"]);
        sb.write_config("[hooks]\ntransparent_prefixes = [\"mywrap\"]\n");
        // Anthology fork: with a rule, a rewrite out of the plain shape is not made.
        assert_eq!(sb.hook_claude_rewrite("mywrap bash -c 'git status'"), None);

        let denied = "mywrap bash -c 'git push'";
        assert_eq!(sb.hook_claude_rewrite(denied), None, "atl hook claude");
        let (code, stdout, _) = sb.run(&["hook", "check", "--agent", "claude", denied]);
        assert_eq!((code, stdout.trim()), (1, ""), "atl hook check");
    }

    /// An already-ATL-prefixed command rewrites to itself, and no agent applies
    /// that: the in-process hosts discard it in `hook_cmd`, and the ones whose
    /// plugin shells out to `atl rewrite` discard it themselves. Only the bare
    /// `atl rewrite` CLI reports it -- see `decision_consistency`.
    #[test]
    fn no_agent_applies_a_rewrite_that_changed_nothing() {
        // The user's own rule covers the line, so the Claude hook has no ask of its
        // own (a typed `atl ...` line with no such rule asks; see the gate tests).
        let sb = Sandbox::with_rules(&[], &[], &["git status"]);

        for agent in ["claude", "pi", "kimi"] {
            let (code, stdout, _) = sb.run(&["hook", "check", "--agent", agent, "atl git status"]);
            assert_eq!((code, stdout.trim()), (1, ""), "agent: {agent}");
        }
        assert_eq!(sb.hook_claude_rewrite("atl git status"), None);

        // The CLI itself still reports it, which is what the delegates guard against.
        assert_eq!(
            Sandbox::bare().rewrite("atl git status"),
            (3, "atl git status".into())
        );
    }

    /// Every install target answers; only a genuine typo is rejected.
    #[test]
    fn answers_for_every_supported_agent() {
        let sb = Sandbox::bare();
        for agent in [
            "claude",
            "copilot",
            "cursor",
            "gemini",
            "droid",
            "vibe",
            "opencode",
            "openclaw",
            "pi",
            "omp",
            "hermes",
            "codex",
            "windsurf",
            "cline",
            "kilocode",
            "antigravity",
            "kimi",
        ] {
            let (code, stdout, _) = sb.run(&["hook", "check", "--agent", agent, "git status"]);
            assert_eq!(
                (code, stdout.trim()),
                (0, "atl git status"),
                "agent: {agent}"
            );
        }
    }

    /// `--agent` selects whose rules are consulted. Hosts read different
    /// settings files, so answering with Claude's verdict for another agent
    /// would misdescribe the very hook being diagnosed: here a Claude deny rule
    /// must not deny for Gemini, which has no rules of its own in this sandbox.
    #[test]
    fn agent_flag_selects_the_hosts_own_rules() {
        let sb = Sandbox::with_rules(&["git status"], &[], &[]);

        let (code, stdout, _) = sb.run(&["hook", "check", "--agent", "claude", "git status"]);
        assert_eq!((code, stdout.trim()), (1, ""), "claude denies");

        let (code, stdout, _) = sb.run(&["hook", "check", "--agent", "gemini", "git status"]);
        assert_eq!(
            (code, stdout.trim()),
            (0, "atl git status"),
            "gemini has no deny rule here, so the rewrite stands"
        );
    }

    #[test]
    fn unknown_agent_is_rejected_rather_than_answered_for_claude() {
        let sb = Sandbox::bare();
        let (code, stdout, stderr) = sb.run(&["hook", "check", "--agent", "nope", "git status"]);
        assert_eq!((code, stdout.trim()), (2, ""));
        assert!(stderr.contains("Unknown agent: nope"), "stderr: {stderr}");
    }

    /// A denied command is not rewritten, and says so distinctly.
    #[test]
    fn reports_a_deny_rule_separately_from_no_rewrite() {
        let sb = Sandbox::with_rules(&["git status"], &[], &[]);
        let (code, stdout, stderr) = sb.run(&["hook", "check", "git status"]);
        assert_eq!((code, stdout.trim()), (1, ""));
        assert!(
            stderr.contains("Denied by a permission rule"),
            "stderr: {stderr}"
        );
    }
}

/// `ATL_REWRITE_HOST` — which delegate is asking, and what that may change.
///
/// A delegate that applies its own exec policy to the rewritten command reads
/// ATL's exit 3 as a *second* approval gate sourced from another agent's
/// settings file (#3908). Naming itself collapses the *default* ask — the case
/// where no rule matched — to allow, and nothing else. An explicit ask rule is
/// the user's own instruction, so it still exits 3 and the host still prompts.
///
/// The load-bearing half is what it must **not** change. Every case below that
/// pins an exit 2 or an exit 1 exists because a host flag that can turn a
/// denied command into an allowed rewrite is worse than the prompt it removes.
mod rewrite_host_scoping {
    use super::Sandbox;

    /// Deny rules on commands ATL can rewrite, so a deny that stopped applying
    /// shows up as an allowed rewrite instead of hiding behind a passthrough.
    const DENY_RULES: &[&str] = &["du *", "git push *"];

    /// The hooks that turn exit 0 into an affirmative allow must not let an
    /// inherited `ATL_REWRITE_HOST` reach `atl rewrite`, or a variable meant
    /// for OpenClaw auto-approves every rewritable command in another agent's
    /// session. Each hook runs as the agent runs it, with the variable set. It
    /// must still hand back the rewrite -- proof that the hook, `jq` and the
    /// built `atl` all ran, so a missing tool fails here rather than passing --
    /// and must not answer with an allow.
    #[cfg(unix)]
    #[test]
    fn affirmative_allow_hooks_ignore_an_inherited_host() {
        let bare = Sandbox::bare();
        // Each host reads its own keys, so each hook is held to its own shape: a
        // Claude hook answering in Cursor's keys would be ignored by Claude Code.
        let hook = "hooks/claude/atl-rewrite.sh";
        let command_at = "/hookSpecificOutput/updatedInput/command";
        let permission_at = "/hookSpecificOutput/permissionDecision";
        let (code, stdout, stderr) =
            bare.run_hook(hook, "git status", &[("ATL_REWRITE_HOST", "openclaw")]);
        let reply: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
            panic!("{hook} gave no JSON ({e}), exit {code}: stdout {stdout:?}, stderr {stderr:?}")
        });
        assert_eq!(
            reply.pointer(command_at).and_then(|v| v.as_str()),
            Some("atl git status"),
            "{hook} did not hand back the rewrite at {command_at}: {reply}"
        );
        assert_ne!(
            reply.pointer(permission_at).and_then(|v| v.as_str()),
            Some("allow"),
            "{hook} auto-allowed under an inherited host: {reply}"
        );
    }

    /// The default ask collapses to allow: that is the whole of what the host
    /// name buys, and the reason the plugin no longer prompts for a command no
    /// rule matched (#3908).
    #[test]
    fn openclaw_collapses_the_default_ask_to_allow() {
        let bare = Sandbox::bare();
        assert_eq!(
            bare.rewrite_as("openclaw", "git status"),
            (0, "atl git status".into()),
            "default verdict must not raise an ask for a self-approving host"
        );
    }

    /// An explicit `ask` rule is the user's own instruction and is *not*
    /// relaxed: the host still gets exit 3 and can prompt. Relaxing it would
    /// discard a rule the user wrote while honouring the deny from the same
    /// file.
    #[test]
    fn openclaw_keeps_an_explicit_ask_rule() {
        let asked = Sandbox::with_rules(&[], &["git status"], &[]);
        assert_eq!(
            asked.rewrite_as("openclaw", "git status"),
            (3, "atl git status".into()),
            "an explicit ask rule must survive the host-name relaxation"
        );
    }

    /// A settings file that exists but cannot be read or parsed may hold deny
    /// rules ATL can no longer apply, so it asks: `git push origin main`, which
    /// the unparseable file denies, exits 3 in both cases even for a delegate
    /// that relaxes the default ask, with a warning naming the file.
    #[test]
    fn openclaw_asks_when_a_settings_file_cannot_be_read_or_parsed() {
        let unreadable = Sandbox::bare();
        let settings = unreadable.project.join(".claude/settings.json");
        std::fs::remove_file(&settings).expect("remove settings");
        std::fs::create_dir(&settings).expect("a directory in place of settings.json");

        let unparseable = Sandbox::bare();
        std::fs::write(
            unparseable.project.join(".claude/settings.json"),
            r#"{"permissions":{"deny":["Bash(git push *)"],}}"#,
        )
        .expect("write settings");

        let file = std::path::Path::new("project")
            .join(".claude")
            .join("settings.json")
            .display()
            .to_string();
        for (sandbox, warning) in [
            (
                &unreadable,
                "[atl] warning: failed to read permissions from ",
            ),
            (
                &unparseable,
                "[atl] warning: failed to parse permissions from ",
            ),
        ] {
            let (code, stdout, stderr) = sandbox.run_with_env(
                &["rewrite", "git push origin main"],
                &[("ATL_REWRITE_HOST", "openclaw")],
            );
            assert_eq!(
                (code, stdout.as_str()),
                (3, "atl git push origin main"),
                "{warning}: {stderr}"
            );
            assert!(
                stderr
                    .lines()
                    .any(|line| line.starts_with(warning) && line.contains(&file)),
                "{warning}: {stderr}"
            );
        }
    }

    /// The suite is hermetic against the variable: `run_with_env` scrubs it, so
    /// exporting `ATL_REWRITE_HOST=openclaw` in a developer's shell cannot turn
    /// `default_verdict_exits_three_never_zero` red on that machine and green
    /// elsewhere. Without the scrub, the child inherits
    /// the value and this call exits 0.
    #[test]
    fn an_exported_host_cannot_relax_a_caller_that_did_not_set_it() {
        temp_env::with_var("ATL_REWRITE_HOST", Some("openclaw"), || {
            let bare = Sandbox::bare();
            assert_eq!(
                bare.rewrite("git status"),
                (3, "atl git status".into()),
                "an inherited host name must not relax the strict caller"
            );
        });
    }

    /// An explicit allow is already exit 0 and stays there.
    #[test]
    fn openclaw_leaves_an_explicit_allow_alone() {
        let sb = Sandbox::with_rules(&[], &[], &["git status"]);
        assert_eq!(
            sb.rewrite_as("openclaw", "git status"),
            (0, "atl git status".into())
        );
    }

    /// The deny matrix: a denied command exits 2 under every host name, with
    /// or without one. No arrangement may turn it into exit 0 (the delegate
    /// applies the rewrite) or exit 1 (the delegate runs the original).
    #[test]
    fn no_host_can_turn_a_deny_into_an_allow_or_a_passthrough() {
        let sb = Sandbox::with_rules(DENY_RULES, &[], &[]);
        for cmd in ["du -sh .", "git push", "git push origin main"] {
            assert_eq!(
                sb.rewrite(cmd),
                (2, String::new()),
                "baseline, no host: {cmd}"
            );
            for host in ["openclaw", "claude", "pi", "hermes", "opencode", "omp"] {
                assert_eq!(
                    sb.rewrite_as(host, cmd),
                    (2, String::new()),
                    "host {host} must still deny: {cmd}"
                );
            }
        }
    }

    /// A deny on one segment denies the compound, for a self-approving host
    /// too (#1213). Without this, `git push && rm -rf /tmp/zz` is handed back
    /// whole and applied.
    #[test]
    fn openclaw_denies_a_compound_carrying_a_denied_segment() {
        let sb = Sandbox::with_rules(DENY_RULES, &[], &[]);
        assert_eq!(
            sb.rewrite_as("openclaw", "git push && rm -rf /tmp/zz"),
            (2, String::new())
        );
    }

    /// Constructs the permission gate cannot decompose stay passthrough, so
    /// the collapse can never hand back an allowed rewrite carrying an
    /// unchecked command.
    #[test]
    fn openclaw_keeps_unattestable_constructs_passthrough() {
        let sb = Sandbox::bare();
        for cmd in [
            "git status $(rm -rf /tmp/x)",
            "git status `rm -rf /tmp/x`",
            "git log > /tmp/out.txt",
            "cat <<EOF",
        ] {
            assert_eq!(
                sb.rewrite_as("openclaw", cmd),
                (1, String::new()),
                "cmd: {cmd}"
            );
        }
    }

    /// No rewrite rule, no rewrite — the host name does not invent one.
    #[test]
    fn openclaw_leaves_a_non_rewritable_command_alone() {
        let sb = Sandbox::bare();
        assert_eq!(sb.rewrite_as("openclaw", "htop"), (1, String::new()));
    }

    /// Every other delegate keeps the #1155 gate: a default verdict exits 3.
    #[test]
    fn other_delegates_keep_the_default_ask_gate() {
        let sb = Sandbox::bare();
        for host in ["claude", "pi", "hermes", "opencode", "omp", "vibe"] {
            assert_eq!(
                sb.rewrite_as(host, "git status"),
                (3, "atl git status".into()),
                "host {host} must not collapse the default verdict"
            );
        }
    }

    /// An unknown, misspelled, empty or differently-cased name fails closed:
    /// it keeps the default gate rather than borrowing a host's behaviour.
    #[test]
    fn an_unrecognized_host_keeps_the_default_gate() {
        let bare = Sandbox::bare();
        for host in ["open-claw", "OpenClaw", "openclaw ", "", "nope"] {
            assert_eq!(
                bare.rewrite_as(host, "git status"),
                (3, "atl git status".into()),
                "host {host:?} must fall back to the ask gate"
            );
        }

        // And it must not weaken a deny either, since the fallback is the
        // stricter of the two behaviours, not another host's rule set.
        let denied = Sandbox::with_rules(DENY_RULES, &[], &[]);
        assert_eq!(
            denied.rewrite_as("open-claw", "git push"),
            (2, String::new())
        );
    }

    /// The version boundary, stated as a property of the transport.
    ///
    /// A delegate built for a newer atl runs against whatever atl the user has
    /// installed. `ATL_REWRITE_HOST` is chosen over an argv flag because an
    /// older binary ignores an unknown variable, while `Commands::Rewrite`'s
    /// positional is `trailing_var_arg = true, allow_hyphen_values = true` and
    /// swallows any flag into the command text — which changes what the
    /// permission gate is shown, and so what it decides.
    ///
    /// This pins that ATL ships no argv token for the host: `--host openclaw`
    /// is command text here exactly as it is on an older binary, so the two
    /// versions cannot disagree about it.
    #[test]
    fn the_host_is_not_an_argv_token_so_versions_cannot_disagree() {
        let sb = Sandbox::bare();
        let (code, stdout, _) = sb.run(&["rewrite", "--host", "openclaw", "git status"]);
        assert_eq!(
            (code, stdout.as_str()),
            (1, ""),
            "`--host` must stay command text, as it is on every older atl"
        );

        // The same corruption the flag form would cause to a deny rule, shown
        // here rather than shipped: the gate is offered `--host openclaw git
        // push`, which no `Bash(git push *)` rule matches.
        let denied = Sandbox::with_rules(DENY_RULES, &[], &[]);
        let (flag_code, _, _) = denied.run(&["rewrite", "--host", "openclaw", "git push"]);
        assert_eq!(
            flag_code, 1,
            "flag-in-command-text loses the deny — the reason the host travels in the environment"
        );
        assert_eq!(
            denied.rewrite_as("openclaw", "git push"),
            (2, String::new()),
            "the environment transport keeps it"
        );
    }

    /// The host name changes the rewrite gate only. A denied command still
    /// records no recall, exactly as without a host.
    #[test]
    fn a_denied_command_records_no_recall_under_a_self_approving_host() {
        let denied = Sandbox::with_rules(&["tail *"], &[], &[]);
        let (code, _) = denied.rewrite_as("openclaw", &format!("tail -n +52 {}", denied.tee_log()));
        assert_eq!(code, 2, "the deny rule must match, or this proves nothing");
        assert!(!denied.recorded_a_recall());
    }
}

/// The shell hooks' version floor, run rather than read: `atl rewrite` first
/// shipped in 0.25.0, and older binaries answer it with exit 2 and nothing on
/// stdout, so a hook that lets them through gets no rewrite and says nothing.
#[cfg(unix)]
mod version_floor {
    use super::Sandbox;
    use std::os::unix::fs::PermissionsExt;

    /// One run of `hook` in a fresh sandbox, so the Claude hook's cached version
    /// check cannot carry over between versions. A stub `atl` comes first on
    /// PATH: it reports `version`, answers every `rewrite` with
    /// `atl git status` and logs each call. Returns the hook's exit code,
    /// stdout and stderr, and the stub's log.
    fn run(hook: &str, version: &str) -> (i32, String, String, String) {
        let sb = Sandbox::bare();
        let bin = sb.home.join("stub-bin");
        std::fs::create_dir_all(&bin).expect("create stub dir");
        let stub = bin.join("atl");
        std::fs::write(
            &stub,
            "#!/bin/sh\n\
             printf '%s\\n' \"$*\" >> \"$STUB_LOG\"\n\
             case \"$1\" in\n\
             --version) echo \"atl $STUB_VERSION\" ;;\n\
             rewrite) echo \"atl git status\" ;;\n\
             *) exit 1 ;;\n\
             esac\n",
        )
        .expect("write stub atl");
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755))
            .expect("make stub atl executable");
        let log = sb.home.join("stub.log");
        let inherited = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&inherited)))
                .expect("PATH entries join");
        let (code, stdout, stderr) = sb.run_hook(
            hook,
            "git status",
            &[
                ("PATH", path.to_str().expect("PATH is UTF-8")),
                ("STUB_LOG", log.to_str().expect("log path is UTF-8")),
                ("STUB_VERSION", version),
            ],
        );
        let calls = std::fs::read_to_string(&log).unwrap_or_default();
        (code, stdout, stderr, calls)
    }

    /// Below the floor, on the last release before it (0.24.0) and on a
    /// one-digit minor (0.9.0, which a string comparison would let through),
    /// the hook warns, exits 0 and never calls `atl rewrite`. At the floor and
    /// on a later major, it calls it and hands the rewrite back with no
    /// warning.
    #[test]
    fn shell_hooks_call_rewrite_only_from_the_release_that_added_it() {
        for hook in ["hooks/claude/atl-rewrite.sh", "hooks/cursor/atl-rewrite.sh"] {
            for version in ["0.24.0", "0.9.0"] {
                let (code, stdout, stderr, calls) = run(hook, version);
                assert_eq!(code, 0, "{hook} on {version}: stderr {stderr:?}");
                assert!(
                    stderr.contains(&format!("atl {version} is too old (need >= 0.25.0)")),
                    "{hook} on {version} did not warn: stderr {stderr:?}"
                );
                assert!(
                    !calls.lines().any(|call| call.starts_with("rewrite")),
                    "{hook} on {version} called atl rewrite: {calls:?}"
                );
                assert!(
                    !stdout.contains("atl git status"),
                    "{hook} on {version} handed back a rewrite: {stdout:?}"
                );
            }

            for version in ["0.25.0", "1.2.0"] {
                let (code, stdout, stderr, calls) = run(hook, version);
                assert_eq!(code, 0, "{hook} on {version}: stderr {stderr:?}");
                assert!(
                    !stderr.contains("too old"),
                    "{hook} on {version} warned: {stderr:?}"
                );
                assert!(
                    calls.lines().any(|call| call == "rewrite -- git status"),
                    "{hook} on {version} did not call atl rewrite: {calls:?}"
                );
                assert!(
                    stdout.contains("\"atl git status\""),
                    "{hook} on {version} did not hand back the rewrite: {stdout:?}"
                );
            }
        }
    }
}
