---
name: 'PR CONFLICTING after build moves: stop at the gate'
description: 'When build moves after checks go green, GitHub flips the PR to CONFLICTING even if merge-tree is clean; stop at the MERGEABLE/CLEAN gate'
metadata:
  type: project
  modified: 2026-12-05
---

Checks went green on a PR head, then origin/build advanced (other PRs merged). gh pr view then reported mergeable CONFLICTING, mergeStateStatus DIRTY. git merge-tree --write-tree origin/build <head> still printed a tree with no conflicts. The lead gate requires MERGEABLE/CLEAN before the commit-tree push, so the run stopped and reported instead of pushing. Why: the green checks ran against the older base, and GitHub state is the gate the lead named. Next time: report the new build commits and the clean merge-tree tree SHA, and ask whether to re-run CI on the merged result.
