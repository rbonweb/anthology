---
name: 'git branch -d refuses after merge even when branch is in origin/build'
description: 'After a PR merge, git branch -d checks HEAD of the main checkout, so it refuses a branch whose tip is in origin/build; merge-base --is-ancestor against origin/build is the real check'
metadata:
  type: project
  modified: 2026-12-07
---

git branch -d tests reachability from HEAD (or the upstream), not from origin/build. In the main checkout HEAD is not build, so it refused chore/anthology-board (tip a0177c15, PR 482 merged as b954f18a). Verified with git fetch origin build then git merge-base --is-ancestor <branch> origin/build, then git branch -D. The remote head branch was not auto-deleted by the merge, so git push origin --delete was needed.
