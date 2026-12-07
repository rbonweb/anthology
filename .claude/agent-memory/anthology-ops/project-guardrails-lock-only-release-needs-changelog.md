---
name: 'Guardrails lock-only release needs changelog text first'
description: 'release.sh refuses anthology-guardrails when a lock-only bump left [Unreleased] empty and no changelog.d fragment'
metadata:
  type: project
  modified: 2026-12-06
---

A lock-only pin bump (anthology-bin in plugins/anthology-guardrails/anthology.lock) changes no plugin text, so CHANGELOG.md ### [Unreleased] under anthology-guardrails stays empty and changelog.d/anthology-guardrails/ does not exist. scripts/release.sh then stops at preconditions with: the ### [Unreleased] section of anthology-guardrails in CHANGELOG.md is empty; write the release notes there first. Why: the script requires release notes for every plugin release, and check-fresh passes first, so only the changelog blocks. Fix: a changelog fragment on build (its own change, with a plugin version bump) before the release run. Do not hand-edit versions.
