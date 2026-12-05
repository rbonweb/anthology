---
name: 'Pushing a comm-tree merge to build closes the PR'
description: 'After the commit-tree push to build, GitHub marks the PR MERGED on its own, with mergeCommit equal to the pushed SHA'
metadata:
  type: project
  modified: 2026-12-05
---

After git push origin <sha>:build, GitHub marked PR #433 state MERGED and set mergeCommit to the pushed SHA, with no gh pr merge call. Why: the merge commit has the PR head as parent 2, so GitHub links it. Check gh pr view N --json state,mergeCommit to confirm instead of merging again. Also: right after checks finish, mergeable can read UNKNOWN for a few seconds; re-read until MERGEABLE and CLEAN before merge-tree.
