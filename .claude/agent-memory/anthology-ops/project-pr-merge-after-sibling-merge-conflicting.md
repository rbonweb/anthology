---
name: 'Sibling PR merge can flip the next PR to CONFLICTING while local merge-tree is clean'
description: 'After merging one PR into build, the next PR showed mergeStateStatus DIRTY on GitHub while git merge-tree against the fetched origin/build exited 0'
metadata:
  type: project
  modified: 2026-12-07
---

Seen on the anthology build branch: PR 479 merged to build at 08c74e2d. PR 478 (head 93deff84) then showed mergeable CONFLICTING and mergeStateStatus DIRTY on GitHub, so gh pr merge refused with "cannot be cleanly created". Local git merge-tree --write-tree against the freshly fetched origin/build (08c74e2d) still exited 0 with a tree. Why it matters: a clean local merge-tree does not prove GitHub will merge. Read gh pr view mergeStateStatus after each sibling merge, and report the conflict to the lead instead of running update-branch on a red-CI PR.
