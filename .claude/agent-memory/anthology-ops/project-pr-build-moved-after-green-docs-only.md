---
name: 'Build moved after green: check the new commits for file overlap before merge'
description: 'When build advances after checks go green, diff the new build commits against the PR files; a docs-only overlap-free move merged clean'
metadata:
  type: project
  modified: 2026-12-06
---

PR 456 (2026-12-06): origin/build moved from 0c6c48f to 5443b911 (PR 455, docs only) after the green run on 2a0bc00b. Ran git diff --stat <old build> origin/build and compared with the PR file list: no overlap, PR gate MERGEABLE/CLEAN, merge-tree clean, merged via commit-tree and pushed fast-forward as cccc253e. Why: the tested code was unchanged, so the merge did not need a new CI run. If files overlap or the gate is not CLEAN, stop and report instead.
