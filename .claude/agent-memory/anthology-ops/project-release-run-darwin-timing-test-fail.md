---
name: 'Release run fails twice on darwin timing ratio test'
description: 'anthology-bin release run 47601120402 failed on build x86_64-apple-darwin twice in the shell fw_h timing test; not a one-off flake'
metadata:
  type: project
  modified: 2026-12-06
---

Release run 47601120402 (anthology-bin v0.2.16) failed on build (x86_64-apple-darwin) on the first attempt and again after gh run rerun --failed. Both times test every_review_shape_is_quick_and_linear_at_100_kb in crates/anthology-shell/tests/fw_h.rs:752 failed on the same assertion. Attempt 1: size 25000 to 100000 ratio about 10.3x (12.5 ms over 1.24 ms). Attempt 2: ratios about 11.1x and 10.7x (16.8 ms over 1.51 ms; 11.7 ms over 1.10 ms). Other build jobs passed both times. Why: the input grows 4x, so a 10x time ratio means growth faster than linear on macOS, not only runner noise; do not treat a second run as a flake without a code check.
