---
name: 'Helper engine final whole-feature review (build 4977f26b) findings'
description: 'Seam findings: --out overwrite outside repo, macOS firmlink private-folder bypass, stale marks give quota/credit, dead quota setting, no run usage for lead'
metadata:
  type: project
  modified: 2026-12-06
---

Head 4977f26b. Verdict: not ready until C1 fixed. C1: helper run --out only checks outside the repo (crates/anthology-helper/src/run.rs check_read_job), so a read job can replace ~/.claude/settings.json or any dotfile with model text; docs suggest a prompt-free allow rule. I: real_path canonicalize+starts_with misses macOS firmlink spelling /System/Volumes/Data/Users/... for --spec and --input behind a repo symlink. I: all connections marked failed (marks never expire; Sonnet 403 marks the whole connection) gives quota/credit exit 3 instead of unavailable. I: config.quota and --urgent are never read by run; HELPER_LINE hardcodes wait. I: lead sees no helper run flags (HELPER_LINE has none, usage is generic) and the docs example --out digest.md is refused. I: Go-only setup fails validate unless both console roles are retargeted. I: --folder is ignored in write mode. Release needs: guardrails above 0.2.24, binary bump and both anthology.lock pins (both still 0.2.15). Why kept: later re-review of the fixes should start from these.
