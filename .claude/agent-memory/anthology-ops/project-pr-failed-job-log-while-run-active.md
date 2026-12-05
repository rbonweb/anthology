---
name: 'Failed job log while the run is still going'
description: 'gh run view --log-failed refuses until the whole run ends; the job log API works once that one job has finished'
metadata:
  type: project
  modified: 2026-12-06
---

gh run view <run> --log-failed fails with "still in progress" while any job in the run is running. gh api --allow-escape-sequences repos/rbonweb/anthology/actions/jobs/<job-id>/logs returns the finished job log even while the run is active. The output is large and gets saved to a file, so grep it for "##[error]" and "FAILED" instead of reading it whole. Why: a red check needs its first error line before the run ends, and the run can take an hour on macOS and Linux shards.
