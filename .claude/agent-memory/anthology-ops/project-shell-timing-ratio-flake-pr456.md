---
name: 'Shell growth-ratio timing test flaked once on the first CI run'
description: 'PR 456 first run: every_review_shape_is_quick_and_linear_at_100_kb in anthology-shell fw_h failed on a 10x ratio; the re-run passed'
metadata:
  type: project
  modified: 2026-12-06
---

PR 456 head 2a0bc00b (2026-12-06): the first CI run failed one test, every_review_shape_is_quick_and_linear_at_100_kb (crates/anthology-shell/tests/fw_h.rs:752), with "$[ nested": size 25000 took 616us, size 100000 took 7.4ms; more than 10 times. Rerun of failed jobs passed. Why: growth-ratio bounds on sub-millisecond timings are noisy on shared runners, so one ratio failure is a flake to re-run once; a second failure is real.
