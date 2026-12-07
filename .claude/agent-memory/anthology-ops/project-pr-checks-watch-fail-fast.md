---
name: 'gh pr checks --watch --fail-fast exits at first red job'
description: 'With --fail-fast, the watch exits 1 at the first failure while other checks still run; re-poll until none are pending'
metadata:
  type: project
  modified: 2026-12-05
---

gh pr checks N --watch --fail-fast --interval 30 returned exit 1 as soon as the ledger job failed, while four rust-test-linux shards were still IN_PROGRESS. Why: a merge or report decided on that exit alone would miss the other reds. Poll with gh pr checks N --json name,bucket,state until no bucket is pending, and read the run with gh run view ID --log-failed only after the run completes (it errors while in progress).
