---
name: 'Local plugin install update after a release sync'
description: 'claude plugin update applies only after restart; marketplace update first'
metadata:
  type: project
  modified: 2026-12-05
---

Order that worked: claude plugin marketplace update anthology, then claude plugin update per plugin. Each update prints the old and new version. The new version applies only after a Claude Code restart, so report it as installed but not yet active. Verify with claude plugin list.
