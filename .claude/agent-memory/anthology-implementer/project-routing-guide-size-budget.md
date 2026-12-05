---
name: 'Routing guide size budget'
description: 'routing-guide.md cap is 5830 chars (workflow v2 round 1); what is pinned and what could not be trimmed'
metadata:
  type: project
  modified: 2026-12-05
---

plugins/anthology/templates/routing-guide.md is capped by guide_test::test_size_and_shape in crates/anthology-runtime/tests/session_start.rs (chars().count(), wc -m agrees). Cap history: 3800, 3950, 4000, 4050, 4100 (all 2026-11-28), 4500 (owner, 2026-12-04), 5350, 5400, 5567, 5668 (lead, 2026-12-05), 5830 (workflow v2 review round 1: the lead accepted a raise; the guide is 5828 with the split rule, the ledger clause, the frontmatter-default line and the pushes-and-probes hand-off). Almost every guide line is pinned by a needle in session_start.rs, so a trim means editing the pin too; the Docker line "Claude Code asks on removals it can not prove safe" is pinned. The Models block is pinned line by line in test_guide_routes_ops_and_states_the_model_tiers; the same rule text lives in skills/large-builds/SKILL.md, docs/agents.md and the vendored writing-plans and subagent-driven-development skills (via vendor/patches/superpowers.patch). Why: each added rule costs guide characters, and the lead decides the cap, never the writer.
