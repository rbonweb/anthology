---
name: 'Routing guide size budget'
description: 'routing-guide.md cap is 5350 chars (owner, 2026-12-05); 5311 after the Haiku-first Models block; what is pinned'
metadata:
  type: project
  modified: 2026-12-05
---

plugins/anthology/templates/routing-guide.md is capped by guide_test::test_size_and_shape in crates/anthology-runtime/tests/session_start.rs (chars().count(), wc -m agrees). Cap history: 3800, 3950, 4000, 4050, 4100 (all 2026-11-28), 4500 (owner, 2026-12-04), 5350 (owner, 2026-12-05, Haiku-first Models block with escalation, Haiku brief rules and the ops hand-off line). The guide is 5311, so about 40 characters remain. The Models block is pinned line by line in test_guide_routes_ops_and_states_the_model_tiers; the same rule text lives in skills/large-builds/SKILL.md, docs/agents.md and the vendored writing-plans and subagent-driven-development skills (via vendor/patches/superpowers.patch). Why: a new rule of about 100 characters needs a cap decision from the owner or the lead once the room is gone.
