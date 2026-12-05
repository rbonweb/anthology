---
name: 'Adding a model-invoked skill: the places it touches'
description: 'A new plugins/anthology/skills folder needs the session_start skills_folder_test list, a DOC_PAGES entry plus README link for its page, and the docs/agents.md skills sentence'
metadata:
  type: project
  modified: 2026-12-05
---

A new folder under plugins/anthology/skills (board, 2026-12-05) touched: the sorted name list in crates/anthology-runtime/tests/session_start.rs (skills_folder_test), DOC_PAGES in crates/repo-tests/tests/docs.rs (count in the array type too), a README Documentation link (README must link every DOC_PAGES entry; it had 94 of 120 lines), and the sentence in docs/agents.md that lists the main session skills. plugin.json needed no bump because 0.6.5 was already above the latest tag 0.6.4 (ADR-036); a changelog.d/anthology fragment is enough.
Why: no single test lists all of these, so a missing one shows up only when that test runs.
How to apply: run the remote test filters "docs us_english" for repo-tests and "skills_folder_test" for anthology-runtime. The docs filter matches test names, so only the slop corpus and README link tests run; read docs.rs for the rest.
