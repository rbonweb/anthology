---
name: 'Memory index union-merge rule: where it lives and what git needs'
description: 'Root lines from setup approve(), plus a per-folder MEMORY.md merge=union that save and reindex write; git reads it from the merging checkout, GitHub ignores it'
metadata:
  type: project
  modified: 2026-12-02
---

Two layers, both in crates/anthology-memory/src/approve.rs. Root: UNION_LINES, written by approve() on setup apply into the root .gitattributes, shown in the setup preview as memory.repo.union_attrs (setup.rs, union_attrs_preview); users must commit it, and ThemeOasis never did. Folder: FOLDER_UNION_LINE (MEMORY.md merge=union) in <note folder>/.gitattributes, written by ensure_folder_union_attr from save.rs write_note and reindex (audit F, PR 397), best effort, never through a symlink. It is committed with the agent memory folder, so it needs no setup. union_rule_in_head (the session-start hint) accepts either: root lines, or a .gitattributes beside every tracked index (git ls-tree). Real-git tests: crates/anthology-memory/tests/union_merge.rs; root-rule cases strip the folder rule. Git reads attributes from the merging checkout, so a main with no rule can conflict once before the first branch carrying it lands; GitHub merge ignores the rule; anthology-mem reindex rebuilds a conflicted index. The project map (reference-project-map.md) conflicts are a wording problem, not a merge-driver one: union would keep both versions of a long bullet. To list which files conflicted in a repo without writing to it, use git log --merges --remerge-diff --name-only. Why: field report of repeated MEMORY.md conflicts across parallel worktrees.
