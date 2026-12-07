---
name: 'Job log API needs --allow-escape-sequences'
description: 'gh api actions job logs refuses output with terminal escapes; pass the flag and grep the persisted file'
metadata:
  type: reference
  modified: 2026-12-06
---

gh api repos/rbonweb/anthology/actions/jobs/<id>/logs fails with "the response contains terminal escape sequences" and exits 1. Pass --allow-escape-sequences. Logs run 65 to 80 KB, so the tool saves them to a file; grep that file for ##[error], FAILED and panicked, then grep -A2 panicked for the first assertion line. A gitleaks job log only shows "leaks found: N" with no rule or file, so the finding detail is not in the job log.
