---
name: 'Anthology hook latency baseline (2026-12-02)'
description: 'Measured per-call cost of each Anthology hook and mod on macOS arm64, and where session time really goes'
metadata:
  type: project
  modified: 2026-12-02
---

Bench on macOS arm64, binary 0.2.11, anthology 0.6.1, guardrails 0.2.20. Claude Code runs matching hooks in parallel, so the Bash chain costs its slowest hook.
- Bash chain: 81-102 ms bench, atl-hook 103 ms median in-session (p95 259). atl binary alone 12 ms; perm classify through the bin/anthology shim 26 ms vs 4.7 ms direct.
- guard.sh 34.5 ms on every tool vs 15 ms binary direct; Edit/Write chain with slop-gate 51 ms.
- guard mask 14 ms at 10 KB, 22 ms at 100 KB, 101 ms at 1 MB; masking prefilter hit 7.1 percent of Bash results.
- session-start.sh 340 ms, of which the binary is 232 ms.
- slop check on a writer worktree 66-88 ms, but 440 ms when the index is racy (fresh clone or worktree under --no-optional-locks).
- Subagent stop to lead notification: 69 ms median; docs-writer 196 ms.
- Hooks were about 0.3 percent of 437 subagent-hours over 3 days; block-and-retry turns, startup knowledge reads (up to 107 K characters per agent) and lead wake-ups cost more.
Recipe: time /bin/sh <hook> with realistic hook JSON on stdin from the repo root; run the four Bash hooks concurrently to match the host. Transcript gaps: tool_use line timestamp to tool_result timestamp; Read and ToolSearch (guard only) are the in-session baseline. Report: .superpowers/sdd/2026-12-02-session-audit/performance.md.
Why: a baseline for later speed work, and to avoid re-measuring from scratch.
