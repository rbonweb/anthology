---
name: 'Attachable skills follow-ups (PR 435) review findings'
description: 'Round 2 at c9fcde13: APPROVE; findings 1-6 closed; open lows are docs saying the error names the copies, uninstall command cannot pick a copy, cap-rejected count when CLAUDE.md is absent'
metadata:
  type: project
  modified: 2026-12-05
---

Round 1 (28759c40, own diff e353332a..28759c40): verify_install unique match, mismatch and plugin list failure paths uninstall, MAX_RULE_ENTRIES = 7 shared by preview and --rules; the 635ec1e1 claim held (ancestor of build and head, repo_approved needs repo_dir equal to the git root, write_setting opens create_new before the cleanup closure). Round 1 findings: SKILL.md missing reasons, two copies failed open, generic CONFIRM note beside "will not help", stale exit-3 docs rows and packs.rs header, preview cut not counted in rules_rejected, thin list-failure test.
Round 2 (c9fcde13, diff 28759c40..c9fcde13): all six closed. Two copies of the pack at this scope and project now return exit 3 with pack.pairs plus error (count, id, scope, project path, "Nothing was removed", uninstall command) and no confirm key; nothing is uninstalled. retry_helps is true only for plugin list failure and not-found (confirm note kept), false for a differing copy and for two copies. rules_rejected counts every entry once names holds 7, test asserts 5 of 12. SKILL.md, docs/skill-packs.md (After the install, exit-code row 3) and the packs.rs header match the code; the list-failure test now asserts the uninstalled text and the failed-uninstall text.
Open lows: docs/skill-packs.md and changelog.d/anthology/50-skills-followups.md say the error "names the copies" but it gives only a count, scope and project; the uninstall command takes id and scope only, so it cannot pick the copy the user does not want; the cap rejects the eighth valid entry even when CLAUDE.md is absent and the reader would send it; the CONFIRM note on a list failure or not-found still says the pack brings hooks or MCP servers, which is untrue for a pack that needed no confirmation (carried over from before).
Method: working tree of the main checkout was on an older commit, so read everything with git show <sha>:path.
