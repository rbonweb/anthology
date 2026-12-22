---
name: 'Superseded CI run ends cancelled with green jobs'
description: 'A push that moves the PR head cancels the old run; its watch exits 1 even when every job passed'
metadata:
  type: project
  modified: 2026-12-22
---

PR 559: run 50979887434 on head 64aa2481 was cancelled by a new push to 35b4fdb3 at 05:26:57Z. Every job it had finished was success or skipped, and the background gh run watch --exit-status exited 1. Why: the run conclusion is cancelled, not a job failure. Check the run conclusion and the current PR head SHA before reading any job result, then watch the run for the new head.
