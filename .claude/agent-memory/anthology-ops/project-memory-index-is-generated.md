---
name: 'Memory MEMORY.md indexes are generated, do not hand-union them'
description: 'Two MEMORY.md indexes that both changed cannot be merged line by line'
metadata:
  type: project
  modified: 2026-12-06
---

The MEMORY.md index files are written by anthology-mem. Each ends with a counter line such as "79 more - use anthology-mem search". A line-by-line union of two indexes gives two counter lines and rows that point at stale or missing notes. Why: the memory copy to build found 7 MEMORY.md files changed on both sides, so the copy stopped and asked the lead to pick one side and regenerate instead.
