---
name: 'Helper engine task 14 (stream parser, failure classes, attempt loop) review findings'
description: 'Head 94c82c8a: brief and rulings hold; CHANGES for init never required, Crashed -1 not stopped, no stall floor, missing is_error read as success, stderr parsed as events'
metadata:
  type: project
  modified: 2026-12-06
---

Head 94c82c8a (crates/anthology-helper/src/attempt.rs, stream.rs, failover.rs, engine.rs). Spec holds. Open: drive checks Init only when an Init event arrives, so a stream with no parsed init skips the apiKeySource guard; Result with is_error absent parses as success; Crashed code -1 returns without run.stop though its doc says the worker is still running; Windows and config stall_secs have no floor, so R1 (stall above 40 s) is unenforced; stderr lines go through parse_line in the fake engine and stream.rs docs, so a forged JSON line on stderr becomes an event; the real result line carries api_error_status but Event::Result drops it, so a final 401 result ("Invalid API key") classifies Down. pycompat loads is iterative (no depth limit) and accepts NaN and Infinity, so cost needs a finite check. Why: Task 17 (engine) and Task 20 (runner) build on these contracts.
