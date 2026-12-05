---
name: 'update-branch on a [skip ci] head starts CI'
description: 'gh pr update-branch makes a merge commit with no skip marker, so checks run on the new head'
metadata:
  type: project
  modified: 2026-12-06
---

When the PR head is a [skip ci] memory-notes commit, gh pr update-branch creates a new merge commit on the head branch. That commit has no skip marker, so CI starts. Why: the skip marker lives on the old head commit only. Check the new head with gh api repos/OWNER/REPO/commits/SHA --jq .commit.message, then gh pr checks N --json name,bucket,state, which reports no checks until CI starts.
