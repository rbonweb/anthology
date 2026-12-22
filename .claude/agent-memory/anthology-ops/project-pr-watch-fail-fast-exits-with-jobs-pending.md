---
name: 'gh pr checks --fail-fast exits 1 while other jobs still run'
description: 'With --fail-fast the watch exits 1 at the first red job, leaving other jobs pending; read the failed job log, then the end state'
metadata:
  type: project
  modified: 2026-12-18
---

gh pr checks 534 --watch --fail-fast exited 1 at 09:00 UTC when two rust-test-linux-shard replay jobs went red, while about 4 jobs were still pending. Why: fail-fast stops the watch at the first failure, so the exit code does not mean the run ended. Use the failed job log (gh api --allow-escape-sequences repos/rbonweb/anthology/actions/jobs/<id>/logs into a temp file, then grep FAILED and panicked) and read gh pr checks once more for the end state.
