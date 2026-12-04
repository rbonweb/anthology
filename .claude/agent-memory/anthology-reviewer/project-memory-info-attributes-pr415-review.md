---
name: 'Memory info/attributes and unapproved exclude (PR 415) review findings'
description: 'Head cba57f0a: git path logic and golden hold; open gaps are exclude order, tracked notes, approve early return'
metadata:
  type: project
  modified: 2026-12-04
---

Head cba57f0a (audit2-K). Verified with real git: rev-parse --git-path info/attributes and info/exclude resolve to the common dir from a linked worktree, relative for the main tree (joined with root), relative for a bare repo; fsx::append_line makes missing parents and adds a missing final newline. memory.sync golden diff: 10 cases, only the agent-folder .gitattributes dropped, nothing else. Open: (1) exclude pair is written after the note and a failure only warns, so the gate fails open; (2) info/exclude does not hide already tracked notes, so MEMORY.md edits still commit and the warning text says git add skips them; (3) approve() returns early on ensure_union_attrs error before lift_agent_memory_exclude; (4) lift and remove_folder_union_attr rewrite through from_utf8_lossy, corrupting non-UTF-8 user lines. Why: how to re-check the PR after fixes without rerunning the whole review.
