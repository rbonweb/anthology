---
name: 'Setup writes rules and agents after apply; repo_approved needs the git root'
description: 'setup main writes --rules and --agents after apply_full; repo_approved also checks repo_dir equals the git root'
metadata:
  type: project
  modified: 2026-12-05
---

anthology setup apply takes --rules (repeatable) and --agents anthology|project. They are handled in setup::main after apply_full returns ok (apply_project_rules in crates/anthology-runtime/src/setup.rs), so apply_full and its many test callers keep their signature. The preview carries project_rules only inside a repo, so every repo preview case in the setup golden changed (bless with scripts/dev.sh golden bless --surface setup; it runs in a container and writes into the worktree). Why: a flag pair that wrote inside apply_full would have changed nine-argument calls in tests/setup.rs.

project::repo_approved now also requires canonical repo_dir(cwd) to equal the root git reports. An empty .git planted in a subfolder makes repo_dir pick the subfolder while git names the real root, so the subfolder file would count under the root approval for the guide and delegation switches and the agent choice. Test: tests/project_rules.rs an_empty_git_folder_inside_an_approved_repo_is_not_approved_for_switches_and_agents.

write_setting makes its temp file with create_new and removes it only after that open succeeded: the temp name holds the process id, so a repo can plant a file or link there and an unconditional remove would delete it.
