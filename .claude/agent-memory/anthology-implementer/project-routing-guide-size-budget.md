---
name: 'Routing guide size budget'
description: 'routing-guide.md cap is 5668 chars (lead, 2026-12-05); 5668 after the evidence-based Models block; what is pinned'
metadata:
  type: project
  modified: 2026-12-05
---

plugins/anthology/templates/routing-guide.md is capped by guide_test::test_size_and_shape in crates/anthology-runtime/tests/session_start.rs (chars().count(), wc -m agrees). Cap history: 3800, 3950, 4000, 4050, 4100 (all 2026-11-28), 4500 (owner, 2026-12-04), 5350, 5400, 5567 (lead, 2026-12-05), 5668 (lead, 2026-12-05, workflow v2: evidence-based Models block, first-review line, parallel dispatch rule). The guide is 5668, so no room remains. The Models block is pinned line by line in test_guide_routes_ops_and_states_the_model_tiers; the same rule text lives in skills/large-builds/SKILL.md, docs/agents.md and the vendored writing-plans and subagent-driven-development skills (via vendor/patches/superpowers.patch). Why: the first draft of the block was 5790; it was compacted by dropping the "Pass the failure log" sentence, shortening brief wording and folding the final-review line into the first-review line. A new rule needs a cap decision from the lead or a trim elsewhere.
