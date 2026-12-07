---
name: 'Ship and learn from real project runs; do not go deep on tests'
description: 'Owner 2026-12-06: keep the core gates, skip extra test and eval hardening; improve from real runs in other projects'
metadata:
  type: feedback
  modified: 2026-12-06
---

Owner 2026-12-06, after a long day of review rounds and test hardening on the helper engine: "Do not go in that deep with tests; you need to improve the stuff with the next runs of other projects."
Why: the owner values shipping and learning from real use in other projects over polishing tests and eval harnesses up front.
How to apply:
- Keep the gates that protect users: one review per task, security review on security code, CI green before merge.
- Stop there. No extra hardening rounds for timing tests, eval scoring, minor findings or "nice to have" checks; put them in the ledger and fix them only when a real project run hits them.
- Prefer finishing and releasing; collect issues from real runs in other projects and fix those next.
