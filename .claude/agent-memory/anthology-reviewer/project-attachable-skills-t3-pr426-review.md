---
name: 'Attachable skills task 3 (PR 426) review findings'
description: 'Round 1 c8e7eece, round 2 a6dcc573: all five findings closed; open minors are temp-file cleanup, read-only target, invisible-char gaps'
metadata:
  type: project
  modified: 2026-12-05
---

PR 426 round 1 at c8e7eece: rules gate and path filter held; five findings. Round 2 at a6dcc573 closed all five: (1) context() now requires fs::canonicalize(repo_dir) == repo_root(cwd) before is_approved, test with a planted empty .git dir and a plain subfolder; cost unchanged (files first, then the same git calls as repo_approved); fails closed on git failure. (2) subagent-start.sh added to shellcheck.sh, cutover_hooks SHIMS, statics.rs shim list. (3) PRECEDENCE names delete literal paths only, test against the floor. (4) is_odd rejects any whitespace but a plain space. (5) write_setting writes .anthology.json.PID.tmp in .claude/ with create_new, copies mode, refuses nlink > 1, renames. SubagentStart matcher "^anthology:" added in hooks.json (regex, matched on agent_type); no test proves it fires in a real Claude Code run, only a statics.rs JSON pin. Open minors: write_setting error path removes a pre-existing file at the temp name (not created by it); a read-only target is now replaced because rename ignores file mode; no fsync; is_odd still lets U+180E, U+2800, U+3164, U+206A-206F, U+FFF9-FFFB through (same set as project::is_stripped); project::state and agent_choice still use repo_dir without the root-equality check. Why: reuse when reviewing Task 4 setup, which calls write_setting.
