---
name: 'Helper test container: gid rule, refusal outcome, and setup --check starts no claude'
description: 'container_gid falls back to the user gid for a gid-0 folder; TestOutcome.refused ends a job without retry; the setup check path spawns nothing'
metadata:
  type: project
  modified: 2026-12-06
---

crates/anthology-helper/src/container.rs: container_gid(folder_gid, user_gid) uses the folder gid, the user gid (anthology_core::sys::getgid) when the folder gid is 0, and refuses only when both are 0. Why: macOS puts /tmp folders in group wheel (gid 0), so write jobs with --test failed. TestOutcome.refused marks a refusal (no test ran); run.rs finish_write returns Stop::failed("test run refused: <text without the refused: prefix>") at once, no retry, res.tests stays not-run. The helper crate denies unsafe, so syscalls go through anthology-core sys.rs. Live acceptance (PR 459) saw an empty ~/.claude/projects/<key>/memory/ after setup apply --check, but the check path (setup.rs run_checks, http::console_check) only makes HTTP calls: measured in Docker with a debug binary, apply --check creates nothing under HOME except the helper config. The folder most likely came from the host Claude Code session whose cwd was the scratch repo, not from our binary. Pinned by a_setup_check_starts_no_claude_and_leaves_no_project_folder in crates/anthology-cli/tests/helper_run.rs (fake claude on PATH makes the folder when started).
