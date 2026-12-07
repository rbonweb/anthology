---
name: 'Check build moved with merge-base before update-branch'
description: 'Compare git merge-base origin/build <PR head> with origin/build to decide whether gh pr update-branch is needed'
metadata:
  type: project
  modified: 2026-12-06
---

Before gh pr update-branch, run git fetch origin, then git merge-base origin/build origin/<PR head branch>. If it equals origin/build, build has not moved past the PR base and update-branch is not needed. Why: it is a local check with no API call, and a PR whose base is current should not get a merge commit that restarts CI.
