---
name: 'Stream fixtures the runner tests depend on'
description: 'What the shared stream fixtures contain and how run.rs tests adapt to them'
metadata:
  type: project
  modified: 2026-12-06
---

tests/data/stream fixtures are Task 14 captures: the init line is not line 0 (hook lines come first), ok result text is ok and cost 3.5e-6, quota-429 names its reset time (2026-12-05T18:00:00Z) only in the assistant error message, after ten api_retry lines. The attempt loop decides on the first api_retry, whose text is rate_limit, so a real 429 gives no resets_at; the runner tests drop the api_retry lines (quota_naming helper) to test the plumbing. Why: fixtures change when Task 14 re-captures, so tests find lines by content, never by index.
