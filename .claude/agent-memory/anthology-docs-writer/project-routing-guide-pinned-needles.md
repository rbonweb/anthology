---
name: 'Routing guide lines pinned by tests'
description: 'Which guide and large-builds phrases tests pin, the 4100 cap, and which guide lines are spare'
metadata:
  type: project
  modified: 2026-12-02
---

Editing plugins/anthology/templates/routing-guide.md: crates/repo-tests/tests/roster.rs (test_guide_has_the_lead_stop_and_per_worktree_rules) pins the exact sentences "Merge conflicts: implementer, in its own worktree: merge base, resolve, push; lead merges last.", "Checks over ~2 min: background or agent, never block.", "No lead coding tasks in plans.", "User stop or pause beats the plan: start nothing new till they say go." and "Before a restart, agents commit work in progress.". crates/anthology-runtime/tests/session_start.rs (guide_test) pins the Lead, Inline only, project-map, commit-author, delete-literal-paths, user-notes, merge-or-pull memory, browser and Docker lines, and chars().count() <= 4100. Add new text after a pinned sentence, never inside it. The guide was 4081 of 4100 before the audit-A rules (never go quiet, no AskUserQuestion while agents run, refusal command, cd into the target repo); it fit at 4096 only after dropping the Docker cleanup detail, the repo-notes location line, the Worth remembering line and the credentials line (agent prompts and large-builds carry them). The golden surfaces (hook.session-start, dev.startup-budget, setup, doctor) do not embed the guide text, so a guide edit needs no bless. Why: the cap leaves almost no room, and the needle tests fail late. Run the check with ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test roster --test docs --test us_english and test -p anthology-runtime --test session_start guide_test.
