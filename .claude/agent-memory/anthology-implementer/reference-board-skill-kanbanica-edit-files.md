---
name: 'Board skill Kanbanica edits touch three files'
description: 'A Kanbanica change in the board skill also needs docs/board.md and a changelog fragment; no test pins the skill text'
metadata:
  type: reference
  modified: 2026-12-06
---

plugins/anthology/skills/board/SKILL.md, docs/board.md (author-check paragraph and per-tracker paragraph mirror it) and a changelog.d/anthology fragment. No repo-tests test pins the skill text; docs.rs and us_english.rs check docs and spelling (the Kanbanica role value for canceled work is a UK spelling, so write the canceled role and never the double-l form). Kanbanica tool params not in the signatures file (add_external_link, link_tasks, start_work, set_task_tags, edit_task_description) come from the loaded MCP tool schemas. Why: the docs page repeats the skill text and drifts if only the skill changes.
