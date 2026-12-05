---
name: 'helper setup: repo facts come from the CLI, and the base needs Task 20'
description: 'Why setup preview and apply take a Repo struct and a switch writer, and the base merge the build needed'
metadata:
  type: project
  modified: 2026-12-06
---

anthology-runtime depends on anthology-helper, so the helper crate cannot call project::repo_approved or write_setting. setup::preview and setup::apply therefore take a Repo {root, approved, helper} built by the CLI, and apply takes the switch writer as a closure. The repo diff is computed in the helper crate in the same format write_setting writes (2-space indent, key last). The check call reads ANTHOLOGY_HELPER_TEST_CONSOLE from the Env in debug builds only, like cmd/helper/connections.rs, so tests point it at the testkit local server and never touch the network. Merging origin/feat/helper-t10 into t22 breaks run.rs (write_test_wrapper gained three arguments); merging origin/feat/helper-t20 fixes it with no conflict. Terms notes: the live table header over the 0 days cells is Data retention (checked 2026-12-06). No guard rules or version query exists in the anthology guard command (only hook and mask), so setup cannot tell whether the installed guard has rule G7.
