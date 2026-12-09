---
name: 'Background gh run watch can exit 1 while the run is still in progress'
description: 'A backgrounded gh run watch reported failed with exit 1 while the run and two Linux shards were still running; read gh run view status before acting'
metadata:
  type: project
  modified: 2026-12-07
---

PR 483 run 47756756073: the backgrounded gh run watch ended with exit 1 while two rust-test-linux shards were still in progress. The run later finished with every job green. Why: the watch exit code is not proof of the run end state. After a watch exits, read gh run view <id> --json status,conclusion or gh pr checks before deciding; re-run the blocking watch in 170 s chunks until it exits clean.
