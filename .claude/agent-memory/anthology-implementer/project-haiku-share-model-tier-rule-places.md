---
name: 'Where the model tier rule lives'
description: 'Every file and pin that holds the Haiku/Sonnet/Opus tier table, and what moves with it (architect budget, startup-budget golden)'
metadata:
  type: project
  modified: 2026-12-05
---

The tier table lives in: plugins/anthology/templates/routing-guide.md (Models block), plugins/anthology/skills/large-builds/SKILL.md (Models and cost), docs/agents.md (Model roles), and the vendored plugins/anthology-superpowers skills writing-plans (Task Model table, Model line) and subagent-driven-development (Model Selection), both changed through vendor/patches/superpowers.patch. Pins: session_start.rs test_guide_routes_ops_and_states_the_model_tiers and the cap; roster.rs test_large_builds_skill_has_the_models_and_cost_rules, test_haiku_first_tiers_reach_the_skills_and_docs, test_haiku_agents_set_effort_and_compaction. Facts: the architect preloads writing-plans, so growing that skill raises the architect startup budget (BUDGET in startup_budget.rs and its pin in anthology-dev/tests/startup_budget.rs) and drifts the dev.startup-budget golden; bless that one surface only. Haiku agents ops, scout, docs-writer carry effort: medium and autoCompactWindow: 100000 in frontmatter (roster.rs FRONTMATTER_KEYS allows both; the startup budget does not count frontmatter). To edit vendored skill text: edit the generated file, copy the git diff hunk into the patch (a hunk that touches the same lines as an earlier hunk must be merged, and later hunks new-side starts shift), then scripts/dev.sh vendor check must print clean. Blank context lines in the patch may be empty lines; git apply accepts them. Why: the tier wording changed three times in one task and each change touched all of these.
