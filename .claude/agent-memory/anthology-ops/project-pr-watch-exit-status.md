---
name: 'Watch exit code from the timeout echo is always 0'
description: 'The timeout || echo wait pattern exits 0 even while checks run, so the background exit code is not a verdict'
metadata:
  type: project
  modified: 2026-12-05
---

The wait pattern timeout 170 gh pr checks N --watch ... > /dev/null 2>&1 || echo still running always exits 0, because echo succeeds. A background-task completion with exit 0 therefore does not mean checks passed. Why: the pattern runs on every timeout. Read gh pr checks N --json name,bucket,state for the verdict, and wait on a run with gh run watch <run-id> using the same timeout pattern.
