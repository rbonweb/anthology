---
name: 'Model tiers: Opus plans and researches, Sonnet builds, Haiku does small work'
description: 'Owner 2026-12-04: Opus only for planning and research; Sonnet for real building and fixing; Haiku for small work (writing, lookups, mechanical jobs)'
metadata:
  type: feedback
  modified: 2026-12-04
---

Owner rule (2026-12-04), after users reported almost no Haiku use and fast token burn:
- Opus: planning and research only (architect, researcher, product-planner).
- Sonnet: building and fixing (implementer, debugger, ui-designer) and reviews.
- Haiku: small things, including writing, lookups, file finds, test-run summaries, CI watching, merges, lock and version bumps, single-file mechanical fixes.
Why: Haiku was nearly unused (one agent, the scout, rarely called) and Opus ran routine work, so customer tokens burned.
How to apply: set agent defaults by these tiers; when dispatching, pass a lower model for small tasks even on a Sonnet agent; never raise a task to Opus unless it is planning or research; hand mechanical polling to background shell watchers or a Haiku agent instead of the lead's own turns.
