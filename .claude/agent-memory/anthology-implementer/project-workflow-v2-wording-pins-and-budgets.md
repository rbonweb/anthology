---
name: 'Workflow v2: where the tier, test-scope and Shell wording is pinned'
description: 'roster.rs pins for the shared test-scope, slow-command, batch-read and tier wording; budgets that moved; goldens to bless; vendor patch regen'
metadata:
  type: project
  modified: 2026-12-05
---

The test-scope override is TEST_SCOPE_RULE in crates/repo-tests/tests/roster.rs (Do section of implementer, debugger, specialist, ui-designer, docs-writer). The slow-command and batched-read lines are SLOW_COMMANDS_RULE and BATCH_READS_RULE, pinned in the shared Shell section of all 14 agents, so every agent grew about 390 bytes and the implementer, architect, debugger, scout and ui-reviewer BUDGET rows rose (startup_budget.rs and its pin in anthology-dev/tests/startup_budget.rs). Tier wording lives in one set of phrases across the guide, large-builds, docs/agents.md, writing-plans and subagent-driven-development, pinned by test_model_tiers_by_evidence_reach_the_skills_and_docs, which also fails when "fix round touching 1-2 files", "1-2 file fix round" or "1-2 file round" appears without "rounds 1-3" within 80 characters. Run it once against a mutated copy to see it red. Guide cap 5668 (session_start.rs guide_test). After a prompt edit, bless dev.startup-budget and dev.upstream-watch (the latter pins the scout budget). Vendored skill text goes through scripts/dev.sh vendor diff superpowers > target/x.patch, then cp over vendor/patches/superpowers.patch, then vendor check; mkdir target first. Why: the wording changed in nine files plus the patch and each pin is a separate remote build slot.
