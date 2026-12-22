---
name: 'Adding an agent to the roster: every list and count it touches'
description: 'ROSTER, repo.rs and its count test, smoke and session_start lists, budget tables, evals, guide row and cap, two goldens, after-work WRITERS for a writer'
metadata:
  type: project
  modified: 2026-12-22
---

Adding qa, code-simplifier and editor (roster 14 to 17) touched: anthology-core ROSTER (sorted; binary version bump plus both Cargo.lock files), crates/repo-tests/src/repo.rs expected_roster AND its unit test the_roster_data_matches_tests_repo_py (hard count), crates/repo-tests/tests/roster.rs (header count, BROWSER_AGENTS for an agent with the web rule, the tier list, the writer name lists for report-at-push and the test-scope rule), crates/repo-tests/tests/evals_layout.rs startup.len(), crates/anthology-dev EXPECTED_ROSTER (tests/smoke.rs), EXPECTED_AGENTS (src/smoke/helpers.rs), BUDGET in src/startup_budget.rs and its verbatim copy in tests/startup_budget.rs, crates/anthology-runtime/tests/session_start.rs AGENTS with a routing guide row, evals route-<agent> plus knowledge-<agent> for a non-worktree agent, docs/agents.md table, plugin.json and a changelog.d fragment, and golden bless of dev.startup-budget and memory.sync only.
A writing agent also goes in WRITERS in plugins/anthology/hooks/mods/afterwork.ts, with the loop in tests/mods/afterwork.test.ts and the list in docs/mods.md; no test fails when it is missing, so a review found it.
Traps: a browser-capable agent says BrowserOS-only rule in Memory, others say browser rule. An edits=docs agent body needs Markdown, main clone and do not commit. Agent body cap is 62 lines. The knowledge library count (knowledge.rs, licenses.rs) changes only when a new knowledge folder is added.
Why: the roster count sits in about a dozen places and only failing tests name most of them.
