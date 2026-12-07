---
name: 'Blocking wait on PR checks in 170 s chunks'
description: 'gh event listen on check_suite events blocks between suite completions; read gh pr checks after each event'
metadata:
  type: project
  modified: 2026-12-06
---

PR 457 head a0bdc7e3 (2026-12-06): one CI run, 47590150931, watched in the background with gh run watch > /dev/null. The foreground Bash calls to wait needed a blocking command, so gh event listen with the check_suite.status.changed event and --timeout 165s was used in chunks. Each event exits after the first suite completes, so re-read gh pr checks and run the listener again while any bucket is pending. Mistake: a second watch on the same run was started while the first ran; stop the duplicate at once. Why: the run-level watch prints nothing useful when redirected, and two watchers on one run add noise without new information.
