---
name: 'Work in medium-small shippable slices and estimate per slice from history'
description: 'Owner 2026-12-05: one PR per small usable slice, lead plans slices first, estimates per slice from measured full cycles (estimates ran 3x long)'
metadata:
  type: feedback
  modified: 2026-12-05
---

Owner rule (2026-12-05, after the helper build was planned as one 33-task branch with a 3-4 hour estimate): work in medium-small shippable slices, plan more as the lead, and estimate from history.

- Slice size: each slice is one PR into build that works and could ship on its own, about 2-5 tasks of 1-3 files each (an agent run of ~20-30 minutes). Never one long integration branch with a single CI run at the end.
- Plan first: before dispatching, the lead cuts the work into slices with a usable result each, orders them by value, and starts the first slice only. Large plans are cut into slices before any build starts.
- Estimates: give the estimate per slice, not for the whole build, from measured durations of the full cycle (agent run + review + fix round + CI + merge), not the agent run alone. Record estimate and actual per slice in the ledger and report the gap.
- History: earlier estimates of 3-5 hours ran 10-15 hours (owner). A task cycle measured 2026-12-05: agent ~25 min, review ~10 min, fix round ~15-25 min, CI + merge ~10-15 min, plus a re-sync when build moves: about 1-1.5 hours per task end to end, less when tasks overlap.
Why: the owner wants results landing in small pieces instead of long runs, and estimates they can trust.
How to apply: every build, Anthology included.
