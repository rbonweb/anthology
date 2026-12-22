---
name: 'New agent review: name lists no test pins'
description: 'When a PR adds an agent, check hooks/mods/afterwork.ts WRITERS and whether a main-clone checker says which tree it tests'
metadata:
  type: project
  modified: 2026-12-22
---

When a PR adds an agent, roster tests catch the counts but not behavior lists. Check plugins/anthology/hooks/mods/afterwork.ts WRITERS (worktree writers get the after-work report check), its loop in plugins/anthology/tests/mods/afterwork.test.ts and the list in docs/mods.md. For an agent without worktree isolation that runs checks, check that its body says which commit it tests. Why: PR 559 (head 64aa2481) added a worktree writer that was absent from WRITERS with every roster list updated.
