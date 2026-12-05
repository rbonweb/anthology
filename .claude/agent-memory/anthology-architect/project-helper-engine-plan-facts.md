---
name: 'Facts that shaped the 2026-12-05 helper engine plan'
description: 'Attribution check is shell only; guard is pure Rust and may be stricter; evals forbid ~/ paths; perm classify knows no anthology subcommand; state.json has no lock; goldens are Python-oracle surfaces'
metadata:
  type: project
  modified: 2026-12-05
---

Why: each fact decided a task in docs/superpowers/plans/2026-12-05-helper-engine.md and none shows from one file.
- The commit attribution rule lives only in plugins/anthology/hooks/no-attribution.sh (grep, text_re); there is no Rust function to reuse. A Rust port needs a parity test against the script.
- The privacy commit check is anthology_memory::commit_scan (scan_diff, scan_message); its ScanContext builder (context) is private in crates/anthology-cli/src/cmd/privacy.rs, so another crate cannot reuse it until it moves.
- The guard is pure Rust now (guard_rules.py is gone); shipped_parity.rs allows Rust to be stricter, never looser. Rule ids live in rules/mod.rs (Rule::ALL); path rules reuse Paths::words_hit and the PROFILE_ROOTS sequence pattern in data.rs and paths.rs.
- evals_layout.rs forbids absolute paths and the home tilde in eval cases and limits Bash to listed exemptions, so a guard eval that names a home path cannot be an eval case.
- perm classify (crates/anthology-cli/src/cmd/perm) knows no anthology subcommand; every anthology command prompts unless the user allows it.
- The permissions mod acts only when approver is person, and the delegation mod gates only Edit, Write and NotebookEdit, so headless claude -p and background Bash are untouched by both.
- anthology-core state.json is written without a lock; std File::lock (Rust 1.100 toolchain) gives a lock without new unsafe code (unsafe is allowed only in anthology-core sys.rs).
- The setup and hook.session-start goldens are difftest surfaces against a Python oracle; new behavior behind a repo switch is tested in crates/anthology-runtime/tests/session_start.rs, and a changed remove output needs a golden bless with a reason.
- The 2026-12-05 helper evaluation read Go usage with the OpenCode OAuth token from opencode auth export, not with the OpenCode API key.
