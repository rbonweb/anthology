---
name: 'Helper engine task 21 (helper run CLI, gate, trust, signals) review findings'
description: 'Head f17a555d: gate order and flags match the brief; gaps are signal paths, trust check shape, key-file as spec or input'
metadata:
  type: project
  modified: 2026-12-06
---

Head f17a555d, range 99a4b43a..f17a555d. Spec holds (gate order, flags, exit codes, tests present). Gaps: (1) process::exit after the 20 s grace skips Cleanup and any TestRunner stop, so a signal during the test phase leaves the container, worktree, branch and inputs copies; the Interruptible wrapper covers only the Engine. (2) a signal-stopped worker unwinds as Crashed, so run_job appends an Outcome::Failed record entry and skews the pass-rate bars. (3) trusted() accepts any path under the cwd repo, so a nested clone with its own .claude hooks counts as trusted; an unresolvable folder counts as trusted; run_job gets the raw path, not the canonical one checked. (4) --spec and --input are not refused when under ~/.config/anthology-helper (brief.md would carry the key to the provider). (5) docker info and the key file read run before the gate reasons that would win; --base with a leading dash goes to git worktree add. Why it matters: the next task that touches run.rs or the T15 swap should re-check items 1 and 2.
