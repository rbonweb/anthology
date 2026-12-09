---
name: 'board github preview and apply need a branch-checked-out worktree'
description: 'board github preview and apply refuse a detached HEAD by design; run them from a worktree on a branch'
metadata:
  type: project
  modified: 2026-12-07
---

Preview and apply refuse a detached HEAD and a dirty tree by design. Create the worktree with git worktree add -b <branch> <path> origin/build, run preview (expect blockers []), then apply. Apply makes chore/anthology-board and commits, and its pr_create hint is wrong: it names base ops/board-labels-run and a templates-and-workflows title. Open the PR to build with the title the lead gives, not the hint.
