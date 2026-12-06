---
name: 'release.sh refuses on lock check-fresh when shipped set changed'
description: 'anthology release stops at preconditions when agents or other shipped files changed after the pinned anthology-bin tag'
metadata:
  type: project
  modified: 2026-12-06
---

release.sh anthology X.Y.Z fails at preconditions with anthology-dev lock check-fresh when plugins/anthology/agents/ or other shipped files changed since the anthology-bin tag pinned in plugins/anthology/anthology.lock. Seen for 0.6.7: scout.md changed after anthology-bin--v0.2.17. Why: the script refuses to ship a binary that does not match the shipped crates. Fix is a new anthology-bin release and lock write, which is a lead decision, not an ops step.
