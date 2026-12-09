---
name: 'Worktree-agent branches outlive their worktree'
description: 'Each agent worktree leaves a local worktree-agent-<id> branch at its merged commit; git worktree remove does not delete it'
metadata:
  type: project
  modified: 2026-12-07
---

Agent worktrees each leave a local branch named worktree-agent-<id> behind after the worktree is removed, often at a merged commit. Cleanup must list these with git branch --merged origin/build and delete them with git branch -d after the worktree goes. Why: a worktree-only cleanup leaves dozens of stale local branches that look like unfinished work.
