---
name: 'Guard path limits appear on two pages'
description: 'The parent-folder mount limit and the path readings since #452 are in SECURITY.md and docs/guardrails.md; change both'
metadata:
  type: project
  modified: 2026-12-06
---

The guard limit that a parent folder mount or copy exposes the helper key folder is stated in two places: the G7 bullet under Guardrail limits in SECURITY.md, and the paragraph after the G7 check list in docs/guardrails.md. The paragraph in guardrails.md also covers G3, because both rules read paths the same way. The list of path readings since #452 (after @ or <, glued or bundled short options, comma lists, brace groups, quoted values) is in both places too. Why: the two pages are read by different people, so an edit to one must be copied to the other or they drift.
