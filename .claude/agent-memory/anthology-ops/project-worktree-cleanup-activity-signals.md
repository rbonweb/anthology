---
name: 'Worktree cleanup activity and dirty checks'
description: 'Worktree file mtimes are checkout times; use admin dirs for activity and git worktree remove as dirty gate'
metadata:
  type: project
  modified: 2026-12-06
---

File mtimes under .claude/worktrees are checkout times, days old, so find with -mmin -30 on worktree files flags nearly everything. For recent git activity, check mtimes under the repo .git/worktrees folder: git writes HEAD, index and logs there. For the uncommitted-changes gate, git worktree remove without --force refuses when the tree has modified or untracked files.
