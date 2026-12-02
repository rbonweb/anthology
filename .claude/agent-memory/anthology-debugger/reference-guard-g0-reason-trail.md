---
name: 'Find which check made a command G0: a temporary trail'
description: 'A track_caller trail over the halt and unproven sites plus a JSON probe test, to classify G0 blocks'
metadata:
  type: reference
  modified: 2026-12-02
---

To find which code path made a command G0 (the verdict alone does not say): add a temporary module to crates/anthology-shell with a thread_local Vec of strings, a #[track_caller] fn n(cond: bool) -> bool that records std::panic::Location::caller() when cond is true, and a take_trail(). Put #[track_caller] on Ctx::halt, take, spend and on_extra in collect.rs (so a halt records its real caller), wrap each "unproven |=" and "incomplete = true" site in collect.rs, lexer.rs and the final unproven expression in analyze.rs with n(...), and add a note at Paths::capped in crates/anthology-guard/src/paths.rs and at past_a_cap in check.rs. A temporary test in crates/anthology-guard/tests reads a JSON list of commands from an untracked scratch folder and prints verdict, cause and trail per command.
Why: on the audit C corpus this split 146 G0 blocks into fail_closed (subscript shapes), runs_written_file, the lexer glob qualifier and group checks, held_program, and the brace cap in paths.rs (which leaves no shell trail at all) in one run.
How to apply: extract blocked commands from transcripts by pairing each Bash tool_use id with a tool_result holding "(G0)"; keep the JSON and the probe out of commits (they hold home paths); revert the instrumentation with git checkout before committing.
