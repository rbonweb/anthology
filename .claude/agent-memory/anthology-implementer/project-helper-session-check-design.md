---
name: 'Helper session-start check: where it lives and how tests reach the fake Console'
description: 'session_check.rs, the 30-minute cache, the 4 s limit, and the debug-only test console that keeps session tests off the real network'
metadata:
  type: project
  modified: 2026-12-06
---

The check is crates/anthology-helper/src/session_check.rs (sentence, sentence_with). repo_extras in crates/anthology-runtime/src/session_start.rs appends its sentence to HELPER_LINE (the constant stays unchanged, so evals and evals_layout.rs need no edit). Calls run on one worker thread; the main thread waits with recv_timeout against one deadline (4 s for all calls), then writes marks and the cache, so a late call never writes. The cache <ah>/helper/session-check.json holds ts, model, enabled ids and one status per connection; it is ignored when older than 30 min, from the future, or made for other ids or model, and cached ids and statuses are re-validated before they are rendered. Timeouts are cached too, so an offline user pays 4 s once per 30 min. Why a debug-only test console: setup::endpoints reads ANTHOLOGY_HELPER_TEST_CONSOLE only in debug builds. Fx::env() in crates/anthology-runtime/tests/session_start.rs points it at a dead port (127.0.0.1:1), so no session test reaches opencode.ai; a test that wants an answer sets it to a TestServer URL. Any new test that turns the helper on and runs session start needs the same.
