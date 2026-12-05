---
name: 'Helper Claude engine: how its tests steer the fake claude'
description: 'The fake claude reads only TMPDIR and HOME because the engine passes nothing else; test the env scrub from the test process own env'
metadata:
  type: project
  modified: 2026-12-05
---

The worker environment is an allow list, so tests/data/fake-claude.sh in anthology-helper can only be steered through names the engine copies: TMPDIR is the capture folder, HOME holds .config/anthology-helper/test.env, and the first stdin line (MODE:ok, hang, orphan, fail, note) picks the behavior. Why: any other variable would be stripped by worker_env.

A parent Env built with .with(secret) never proves env_clear works, because the secret is not in the real process environment. Assert instead that every captured variable name is on the allow list: cargo test sets CARGO_* in the test process, so a missing env_clear shows up (mutation checked).

The engine removes the empty projects/<key>/memory folder Claude Code makes (ruling R6) for both the given and the canonical folder spelling, only when this run created it and only while empty (rmdir). A worker that exits while a child still holds its output pipe is handled by killing the group once sys::exited reports the worker gone; a pid is safe to signal until the child is reaped.

When the shared remote build host stalls (rsync hung for many minutes, all agents), scripts/rust-test.sh locally in Docker builds and tests the crate in about a minute. rustfmt groups consecutive pub mod lines in lib.rs and reorders them: put a blank line between your own lines and the neighbors to keep append-only edits.
