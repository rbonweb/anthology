---
name: 'Setup writes rules and agents after apply; repo_approved needs the git root'
description: 'setup main checks then writes --rules and --agents; the rules entry cap is seven; repo_approved also checks repo_dir equals the git root'
metadata:
  type: project
  modified: 2026-12-05
---

anthology setup apply takes --rules (repeatable) and --agents anthology|project. main first refuses bad --rules values (usage error, exit 2, nothing applied: rules_problem in crates/anthology-runtime/src/setup.rs, using project_rules::rules_entry_ok, the same shape and file checks the reader makes), then calls apply_full, then writes through apply_project_rules, so apply_full and its many test callers keep their signature. Refused values are shown escaped and cut, never raw. Args reach main as Strings (the CLI wrapper converts lossily), so a non-UTF-8 name shows up as U+FFFD, which is_odd rejects.

The rules entry cap is project_rules::MAX_RULE_ENTRIES = MAX_RULES - 1 (seven): CLAUDE.md takes one of the eight files every agent reads. The preview's rules list and --rules both use it, so a repo cannot show eight entries that setup then refuses to write. Entries past the cap are dropped without a count, and rules_entry_ok does not apply the count or the duplicate check; the reader does.

The preview carries project_rules only inside a repo, so every repo preview case in the setup golden changes with its fields (bless with scripts/dev.sh golden bless --surface setup; it runs in a container and writes into the worktree). Preview rules shows only usable entries (at most MAX_RULE_ENTRIES), rules_rejected counts the rest, null means no rules key, [] means a key that is not a list.

project::repo_approved also requires canonical repo_dir(cwd) to equal the root git reports. An empty .git planted in a subfolder makes repo_dir pick the subfolder while git names the real root, so the subfolder file would count under the root approval for the guide and delegation switches and the agent choice. Test: tests/project_rules.rs an_empty_git_folder_inside_an_approved_repo_is_not_approved_for_switches_and_agents.

write_setting makes its temp file with create_new and removes it only after that open succeeded: the temp name holds the process id, so a repo can plant a file or link there and an unconditional remove would delete it. Test: tests/project_rules.rs a_failed_write_never_deletes_a_temp_file_it_did_not_create.
