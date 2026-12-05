---
name: 'Wait for the new CI run after update-branch by its ID'
description: 'After gh pr update-branch the new head run does not show at once; the old head run is canceled and its watch returns, then the new run ID appears'
metadata:
  type: project
  modified: 2026-12-06
---

After gh pr update-branch, gh run list shows the old head run still in progress for a short time, then it is canceled and a new run for the new head is queued. Waiting on the old run ID with timeout 170 gh run watch returns when it is cancelled; list the branch runs again, take the run whose headSha is the new head, and watch that ID in timeout 170 chunks. Checks can read no checks reported until the new run starts. Why: PR 454 update-branch, 2026-12-06: the new run was not listed until the old run was cancelled.
