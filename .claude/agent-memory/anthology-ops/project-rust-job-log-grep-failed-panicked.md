---
name: 'Grep Rust job logs for FAILED and panicked, not error'
description: 'Grepping a Rust job log for "error" matches every passing test name with errors in it; grep for FAILED, panicked and ##[error] instead'
metadata:
  type: project
  modified: 2026-12-06
---

Rust job logs contain test names like usage_errors_exit_2 and a_failed_fetch that match a plain error or failed grep, so the match list is mostly passing tests. Grep for "\.\.\. FAILED", "panicked at" and "##\[error\]" to find the real failure, then sed the lines after the panic for the message. Why: on PR 466 head afe5922c the first grep hid the roster failure line under about 90 passing lines.
