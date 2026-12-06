---
name: 'Dropping an agent preload: the knowledge eval case must follow'
description: 'Emptying a roster preloads list moves evals/knowledge-<agent>/case.yaml (Skill grant, two graders, prompt ending); the smoke already handles it'
metadata:
  type: project
  modified: 2026-12-06
---

When expected_roster() in crates/repo-tests/src/repo.rs gives a non-worktree agent an empty preloads list, evals/knowledge-<agent>/case.yaml must match: no Skill in allowed_tools, no preload-not-invoked or preload-quoted grader, prompt ends reply DONE. Test: evals_layout roster_case_tests test_knowledge_cases_read_the_startup_files_in_order. Worktree agents have no such case; their smoke (knowledge_read_writers.rs) already switches on empty preloads. Why: commit d452b778 moved architect to load writing-plans with the Skill tool, left the case stale, and build CI went red. Also run cargo fmt on crates/anthology-dev/tests/smoke.rs after editing EXPECTED_ROSTER rows: short rows collapse to one line.
