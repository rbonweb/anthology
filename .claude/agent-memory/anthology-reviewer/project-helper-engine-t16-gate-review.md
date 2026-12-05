---
name: 'Helper engine task 16 (session-start helper line, gate) review findings'
description: 'Head e32488f0 plus T10 merge: spec holds, APPROVE with minors; repo_approved spawns 3 git per call, session start now calls it up to 3 times'
metadata:
  type: project
  modified: 2026-12-05
---

Task 16 (gate.rs config_ready, HELPER_LINE in repo_extras): line text byte-equal to plan line 610; guide-off and no-guide paths skip repo_extras so no line; config::load Err and keyfile errors are dropped by let-else and is_ok, nothing reaches the system message. Cost: project::repo_approved runs 3 git spawns (rev-parse --show-toplevel, remote, remote get-url or main_root); with helper true in an approved repo session start now calls it 3 times (switch_notes opt_in_state, MAP_LINE, new opt_in_state), 9 spawns vs 6; repos without helper true pay only one extra anthology.json read. Fix idea: nest the helper check under the MAP_LINE approved branch. Tests for bad config or key file assert only context, not absence of a systemMessage. keyfile::load enforces mode == 0o600 exactly (a 0400 file gives BadMode); gate and helper run share check_key_file so they agree; relax in keyfile, never in gate. Why: reviewers can reuse these cost numbers for later session-start additions.
