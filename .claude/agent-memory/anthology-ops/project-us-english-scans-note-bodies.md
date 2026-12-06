---
name: 'us_english scans note bodies too'
description: 'us_english reads every tracked file body, not only the generated MEMORY.md index lines'
metadata:
  type: project
  modified: 2026-12-06
---

The us_english test reads every tracked file, so a UK word quoted in a note body fails it at that file and line, the same as in an index line. Why: the notes-sync run for build failed on a note whose body quoted a UK spelling, and the fix was to describe the word without quoting it. How to apply: before committing added notes, grep them for UK forms and reword any quote of one; run the us_english test after the last edit.
