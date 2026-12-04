---
name: 'Routing guide size budget'
description: 'routing-guide.md cap is 4500 chars (owner, 2026-12-04); 4309 after the ops row and Models line; what is pinned'
metadata:
  type: project
  modified: 2026-12-04
---

plugins/anthology/templates/routing-guide.md is capped by guide_test::test_size_and_shape in crates/anthology-runtime/tests/session_start.rs (chars().count(), wc -m agrees). Cap history: 3800, 3950, 4000, 4050, 4100 (all 2026-11-28), then 4500 (owner, 2026-12-04, for the ops row and the Models line). The guide is 4309 after audit 2 task N, so about 190 characters remain. Lines pinned by tests: see the routing-guide-pinned-needles note of the docs-writer. Why: a new rule of about 100 characters needs a cap decision from the owner or the lead once the room is gone.
