---
name: 'skill-discovery clean check reads every checkout; memory exemption is repo-relative'
description: 'Agent worktrees sit under the repo at .claude/worktrees/agent-*; the clean check and the memory exemption must account for them'
metadata:
  type: project
  modified: 2026-12-05
---

Agents run in worktrees under the repo, at .claude/worktrees/agent-*. A clean-tree check that reads only the repo root misses each worktree and counts the nested worktree entries as work. So the skill-discovery smoke reads git worktree list --porcelain and runs git status in every checkout; in the main checkout it skips the .claude/worktrees/ entries. The memory exemption is repo-relative: an absolute path loses the repo folder and the agent worktree folder, then must start with .claude/agent-memory/ and hold no .. segment, so src/.claude/agent-memory/x counts as work. Why: a memory-only worktree shows as a nested entry and failed the clean check in the round-2 review of PR 431.
