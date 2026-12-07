---
name: 'Setup skill fenced commands are pinned by cutover_skills'
description: 'Every fenced line in the setup SKILL.md must start with the wrapper plus setup or helper setup, or be one of three listed terminal lines'
metadata:
  type: project
  modified: 2026-12-06
---

crates/repo-tests/tests/cutover_skills.rs every_skill_command_runs_the_anthology_wrapper reads each fenced line of the setup skill. A line must start with the bin/anthology wrapper and either setup or helper setup, or be one of the USER_TERMINAL_LINES (the key-folder mkdir, mv and chmod the skill prints for the user). Why: the helper step added both kinds and the test went red only in the merged branch. A new fenced command in that skill needs the test list changed too.
