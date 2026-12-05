---
name: 'skill-discovery clean check reads every checkout; memory exemption is repo-relative'
description: 'Agent worktrees sit under the repo at .claude/worktrees/agent-*; the clean check reads NUL output, skips only listed worktrees, and skips a gone folder'
metadata:
  type: project
  modified: 2026-12-05
---

Agents run in worktrees under the repo, at .claude/worktrees/agent-*. The skill-discovery smoke reads git worktree list --porcelain and runs git status --porcelain -z --branch in every checkout. In the main checkout it skips only paths equal to or under a listed worktree repo-relative path, so a stray file elsewhere in .claude/worktrees/ is work. A listed folder that is gone is skipped and noted as a problem, not an error. The memory exemption is repo-relative: an absolute path loses the repo folder and the agent worktree folder, then must start with .claude/agent-memory/ and hold no .. segment. Why -z: git quotes non-ASCII paths in newline output, so starts_with misses them; split on NUL and read a rename or copy entry (R or C in XY) as two fields. The git helper trims its output, so the --branch header is first and keeps the first entry leading blank. Prove each guard by deleting it and watching a test go red; the .. test needs a path that starts in the memory folder and climbs out. Why: PR 431 review rounds 2-4.
