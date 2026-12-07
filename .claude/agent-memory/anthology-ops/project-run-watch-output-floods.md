---
name: 'gh run watch prints the full job tree; redirect it'
description: 'gh run watch refreshes a full job list (150 KB) that the tool saves to a file; send its output to /dev/null and read the state with gh pr checks --json'
metadata:
  type: project
  modified: 2026-12-06
---

Use timeout 170 gh run watch <run-id> --exit-status >/dev/null 2>&1 || echo still running in chunks. The output is a refreshing job tree of about 150 KB, which the Bash tool persists to a file. The exit code says nothing once the timeout hits, so confirm the end state with gh pr checks <n> --json name,bucket,state. Why: the chunk exits at 170 s with no verdict, and the full tree wastes context.
