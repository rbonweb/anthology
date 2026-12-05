---
name: 'Find uncommitted memory notes in the main checkout without git -C'
description: 'Shell rule blocks git -C on the shared checkout; diff against a build worktree instead'
metadata:
  type: reference
  modified: 2026-12-06
---

The shell rule forbids git -C on the shared checkout. To list new and changed memory notes there, run find -type f on the two memory folders in the main checkout, then diff -rq against the same folders in your own worktree after checking out the target branch. Files only in the main checkout are new. Files that differ on both sides need a decision before any merge. Why: this avoids git status on a shared checkout while giving the same list.
