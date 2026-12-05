---
name: 'Attachable skills task 8 (PR 431) review findings'
description: 'Round 4 at head 6a6dac82 (range 83ef64d5..6a6dac82): APPROVE. Findings 1-5 closed; finding 6 parked. Remaining: log --name-only is rename-dependent (add --no-renames), pre-existing'
metadata:
  type: project
  modified: 2026-12-05
---

Round 4 at head 6a6dac82 (range 83ef64d5..6a6dac82). Verdict APPROVE. Round 3 (head 4cd3cf00) verdict was CHANGES.

Closed: finding 1, the dot-dot test now uses paths that start in the memory folder and climb out, both direct and through an agent worktree (skill_discovery.rs test at line 910). Finding 2, quoted paths: git status and log now run with -z, so no quoting (porcelain_paths line 320, log_names line 341). Finding 3, main checkout filter: only listed worktree folders are skipped, through is_nested (line 393). Finding 4, budget pins: the evals.yml step fallback and the CONTRIBUTING sentence are now pinned exactly (crates/repo-tests/tests/evals_layout.rs). Finding 5, a gone folder: a problem line, the run goes on (checkout_statuses line 363).

Round 4 checks:
- The branch header: git status -z --branch ends its header with NUL (checked on this checkout). The header is the first field, so the trim (strip_ws, pycompat str.rs 159 and is_space 27, NUL not trimmed) cannot touch the first real entry. Without the header, " M a.txt" would slice to ".txt". The detached header "## HEAD (no branch)" is skipped by starts_with("## ").
- Rename and copy: R or C in XY consumes the next NUL field as the old path. Order new then old matches git -z docs. Correct.
- is_nested: agent-1 does not match agent-10 in either direction; trailing slash is trimmed; an exact match counts.

Open, pre-existing, not from this diff: git log --name-only is rename-dependent. For commit 598ba831, log listed the old name and omitted the new one, while diff-tree -M listed the new one. Fix: add --no-renames to the log call (line 606). Low.

Unverified: no test or build run; stub tests read by hand. evals.yml has no pull_request trigger.

Not reviewed: the implementer MEMORY.md index diff (an index of another agent, 8 lines removed). Lead to check.
