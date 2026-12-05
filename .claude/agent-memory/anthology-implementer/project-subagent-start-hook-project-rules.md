---
name: 'SubagentStart hook and project rules: where it lives and what it pins'
description: 'project_rules.rs, subagent-start.sh, the three hooks.json pins, and why worktree agents only see committed rules'
metadata:
  type: project
  modified: 2026-12-04
---

The SubagentStart hook sends an approved repo rules files to every anthology: agent. Code: crates/anthology-runtime/src/project_rules.rs (rules_files, context, run, write_setting), the hook arm in crates/anthology-cli/src/cmd/hook.rs (subagent_start_main takes the runner so a test can panic it), and plugins/anthology/hooks/subagent-start.sh (fail-open like commit-privacy.sh: no bootstrap, prints only an exit-0 output that starts with a brace).

Adding a hook event to plugins/anthology/hooks/hooks.json moves three pins: cutover_hooks.rs the_hook_events_are_the_pinned_ones, shims/statics.rs anthology_hooks_json_runs_session_start_sh_and_keeps_atl_hook, atl_install.rs test_hooks_json_shape (names sorted).

Why it matters: SubagentStart cwd is the agent own worktree for worktree agents (spike B), so rules are read from repo_dir(cwd) there. A rules file that is untracked in the main clone never reaches a worktree agent; commit it. Approval still works from a worktree because it keys on the git remote. project::config now refuses a symlinked .claude/anthology.json; write_setting refuses links too (also the .claude folder).

Tests: tests/project_rules.rs in anthology-runtime and tests/subagent_start.rs in repo-tests (Sandbox plus a fake binary, each shell). A mutation run proved each guard (approval, agent prefix, path escape, size, odd names, links, exit code) has a red test; to prove several guards in one run, put each slipping value in one list and read which extras show in the left side of the assert.
