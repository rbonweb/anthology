---
name: 'macOS shard fails on /private/var vs /var temp path in helper test'
description: 'PR 454 head 41fd744b: rust-test-macos shards fail on a_read_job_writes_the_answer_to_out because the temp dir path has a /private prefix'
metadata:
  type: project
  modified: 2026-12-06
---

On the macOS runners the test a_read_job_writes_the_answer_to_out (crates/anthology-helper/tests/run.rs:1456) fails: the left value is /private/var/folders/.../T/.tmpXXXX and the right is /var/folders/.../T/.tmpXXXX. macOS resolves /var to /private/var, so a path compare must canonicalize both sides. Seen on PR 454 head 41fd744b (run 47581835832); both rust-test-macos-shard jobs and the rust-test-macos aggregator went red, Linux shards passed. Why: the lead needs to know the red is a path-canonicalization assert on macOS, not a flake, before deciding a rerun.
