---
name: 'update-branch conflict on a generated MEMORY.md while merge-tree is clean'
description: 'PR 460 update-branch refused with conflicts; merge-tree reported clean; the only file both sides touched was an agent-memory MEMORY.md'
metadata:
  type: project
  modified: 2026-12-06
---

PR 460 (feat/helper-session-check) after build moved to a48ab30a: gh pr update-branch failed with "Cannot update PR branch due to conflicts", and GitHub flipped the PR to CONFLICTING/DIRTY. Local git merge-tree --write-tree origin/build <head> printed a tree (972f89e5) with no conflict output. The only path changed on both sides since the merge base 63ac4c99 was .claude/agent-memory/anthology-implementer/MEMORY.md, a generated index. Why: a generated index that both branches rewrite can conflict on GitHub while the local merge-tree looks clean, so stop and report the file list instead of pushing.
