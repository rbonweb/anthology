---
name: 'Merge PR into build via commit-tree'
description: 'How a green PR merges into build in this repo, with no worktree'
metadata:
  type: project
  modified: 2026-12-05
---

Merge route: git merge-tree --write-tree origin/build <PR head SHA> gives the merged tree; stop if it reports conflicts. Then git commit-tree <tree> -p <origin/build SHA> -p <PR head SHA> -m "Merge pull request #N from owner/branch". Verify the new commit: ^1 is the build SHA, ^2 is the PR head, and ^{tree} is the merge-tree output. Push with a plain fast-forward push: git push origin <sha>:build (no force). No worktree is needed. Why: the merge tree equals the tested tree, so no re-run is needed; the Bash shell cannot run git inside a temp worktree outside .claude/worktrees/, and EnterWorktree only enters worktrees under that folder.
