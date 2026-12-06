---
name: 'Routing guide lines pinned by tests'
description: 'Which guide and large-builds phrases tests pin, the guide character cap (5901 now), and what room is left'
metadata:
  type: project
  modified: 2026-12-06
---

Editing plugins/anthology/templates/routing-guide.md: crates/repo-tests/tests/roster.rs (test_guide_has_the_lead_stop_and_per_worktree_rules) pins the exact sentences "Merge conflicts: implementer, in its own worktree: merge base, resolve, push; lead merges last.", "Checks over ~2 min: background or agent, never block.", "No lead coding tasks in plans.", "Brief by plan path and task ID; agents read the plan.", "User stop or pause beats the plan: start nothing new till they say go.", "Before a restart, agents commit work in progress." and "tag images, name containers per worktree". crates/anthology-runtime/tests/session_start.rs (guide_test) pins the Lead, Inline only, project-map, commit-author, delete-literal-paths, user-notes, merge-or-pull memory, browser and Docker lines, and chars().count() <= the cap in test_size_and_shape. Add new text after a pinned sentence, never inside it.

The cap is 5901 now, not 4100: the board line (owner, 2026-12-05) raised it, and the guide is exactly 5901 characters with it. So a new routing-guide line needs room made by tightening unpinned lines first, and the owner sets the cap. The list of unpinned lines that were safe to tighten was true at 4096 characters; re-check it against the file before cutting. The hook.session-start golden holds only a synthetic guide fixture, so a guide edit needs no bless.

Why: the cap leaves almost no room, and the needle tests fail late. Check with a local run: a rust:1.100-slim container with only the worktree mounted, running cargo test --locked -p repo-tests --test docs --test cutover_docs --test us_english --test roster, and cargo test --locked -p anthology-runtime --test session_start with guide_test as the filter. The session_start filters run in the same container, as separate cargo commands.
