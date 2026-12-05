---
name: 'Poll PR checks as compact JSON'
description: 'gh pr checks --watch floods output; poll with --json name,bucket,state'
metadata:
  type: project
  modified: 2026-12-05
---

gh pr checks <n> --watch --fail-fast refreshes every 10 s and prints the full table each time, which overflows the tool output. Poll with gh pr checks <n> --repo rbonweb/anthology --json name,bucket,state inside a timeout 170 loop instead. Why: the compact JSON shows which jobs are still IN_PROGRESS without the flood, so each wait call stays small.
