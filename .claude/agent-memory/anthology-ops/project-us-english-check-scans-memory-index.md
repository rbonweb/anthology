---
name: 'us_english test also scans generated MEMORY.md indexes'
description: 'The us_english test flags a UK word in a note description through the generated ops MEMORY.md line, not only in the note'
metadata:
  type: project
  modified: 2026-12-06
---

The us_english test reads the generated MEMORY.md index lines too, so a UK spelling in a note description fails it at the index line. Why: the notes-sync run failed on a UK spelling of the word for stopping a run, in a description, and the index is generated from it. How to apply: fix the spelling in the note itself with an edit, then run anthology-mem reindex --agent ops; never edit the MEMORY.md by hand.
