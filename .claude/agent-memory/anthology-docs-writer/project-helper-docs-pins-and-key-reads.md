---
name: 'Helper docs: pinned text and key-read facts'
description: 'Helper page text that tests pin, and the key-read and session-line facts a helper docs edit must match'
metadata:
  type: project
  modified: 2026-12-06
---

Pinned text: docs/helper.md must keep the helper disclaimer and the key responsibility line word for word, because crates/repo-tests/tests/docs.rs checks both on README.md and on that page. The setup skill: its three USER_TERMINAL_LINES (the mkdir, mv and chmod lines for an old key file) are pinned in crates/repo-tests/tests/cutover_skills.rs, and every command line in the skill must start with the anthology wrapper followed by helper setup. Key reads, from the code: check_key_file in crates/anthology-helper/src/keyfile.rs loads the key value and drops it; find_key_files opens each regular .env file in the key folder to find the variable line, but keeps only the names. So a docs sentence that says setup reads only names is wrong. Session line: repo_extras in crates/anthology-runtime/src/session_start.rs adds the helper line only when the repo is approved, the switch is true and gate config_ready passes, and only after the routing guide, so routing_guide false and host mode (no guide) show no line. Why: these were the claims that a docs edit got wrong during the final review, and the two pins fail a docs test if the wording drifts.
