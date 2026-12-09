---
name: 'Triage an eval or smoke failure where the haiku model never issued the Bash call'
description: 'How to tell a model flake from a guard regression in CI eval failures that only cut a 160-character reason'
metadata:
  type: reference
  modified: 2026-12-06
---

A failure message such as "G1 did not block the Playwright install (exit 0: live-guard-ok ...)" is misleading: the exit number is the claude process exit code (p.code in crates/anthology-dev/src/smoke/cases/live_guard.rs), not the command exit. The snippet is the first 160 characters of tool results joined with hook output, so the SessionStart hook text right after the echo result means the second Bash call produced no tool result at all. Triage steps: (1) check whether other smokes in the same run that use the same seeded binary and the same Playwright command passed (live-seed, atl-rewrite): then the guard works; (2) feed the hook JSON to the tree guard with scripts/rust-test.sh run sh -c (cargo run -q -p anthology-cli --locked -- guard hook --shim); (3) replay the case prompt with claude -p --model haiku and the three plugin dirs a few times; (4) compare turns and cost in result.json: guard-g1 0 Bash calls in 1 turn is a text-only reply. Why: the artifact keeps no trace.jsonl and no stream, only result.json, smoke.json and report.html, so a model that skips a tool call looks like a guard failure. Evals run one sample per case (runs: 1), so one skipped call scores 0.000. Result of the 2026-12-05 run 47555192189: both failures were haiku skipping the Playwright command, 4 of 4 and 1 of 1 local replays passed, nothing in the repo changed.
