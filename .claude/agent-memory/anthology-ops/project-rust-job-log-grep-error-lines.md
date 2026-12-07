---
name: 'Rust CI job logs: grep the persisted file for the error lines'
description: 'Rust test job logs run 100-240 KB; the aggregator job only says shards failed, so grep the shard log for error lines'
metadata:
  type: project
  modified: 2026-12-06
---

Rust test job logs are 100-240 KB, so gh api job logs output is saved to a file. The aggregator job rust-test-linux only prints "the shards ended with failure". Grep the saved file for "##[error]|panicked|FAILED|test result: FAILED" to get the decisive lines from each failing shard job. Why: the cargo test failure sits in the shard job log, not the aggregator log, and reading the whole file wastes context.
