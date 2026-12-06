---
name: 'cutover_docs test fails on a python mention in .superpowers acceptance notes'
description: 'PR 459 head 099585dd: rust-test-linux shards fail on after_the_cutover_python_is_mentioned_only_where_allowed (cutover_docs.rs:201)'
metadata:
  type: project
  modified: 2026-12-06
---

PR 459 head 099585dd05dff230e15f3b6a760b1173acffe952 (run 47594994030): rust-test-linux-shard (plain-rest) and (all-rest) fail on test after_the_cutover_python_is_mentioned_only_where_allowed in crates/repo-tests/tests/cutover_docs.rs:201. The assertion lists .superpowers/sdd/2026-12-05-helper-eval/acceptance.md:3, which has a python command in an acceptance note. Why: the test scans first-party notes, so a python command in an acceptance file fails the Linux shards; the rust-test-linux aggregator then fails with only shards ended with failure. Read the shard job logs for the panic line; the aggregator log has no test name.
