---
name: 'Helper engine task 27 (setup skill step 8, remove helper_data) review findings'
description: 'Head aa7b733e: remove guards match atl_history; CHANGES for skill step refs, repo-on preview gap, loop on errors, stray_key_files not in any ref'
metadata:
  type: project
  modified: 2026-12-06
---

Head aa7b733e (base origin/build, needs T24 for the CLI). remove: helper_data_target repeats history_target body (same lexists, is_symlink, is_dir guards, std remove_dir_all does not follow links); path equals anthology_helper::config::helper_dir (anthology_home/helper), no cross-crate pin. Skill step 8 gaps: sub-steps are numbered 1-7 so "step 1" and "step 4" in 8.2 and 8.7 read as 8.1 and 8.4; second preview omits --repo-on and T24 preview only reports a repo file error when repo_on is set, so apply writes config.json first and then fails with config_written true; errors loop has no cap; stray_key_files exists in no ref I could search (T24 preview early return for offer false has only offer, key_files, go_seen, says); mv target folder is not created or set to 700. Why: T24 find_in lists only files that define an OpenCode key var, so stray names are not other credentials. SECURITY.md lines 54-61, docs/setup.md:150 and README:69 list what remove deletes and do not name helper.
