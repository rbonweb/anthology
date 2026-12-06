---
name: 'Where the large-builds rules are summarized in docs'
description: 'docs/agents.md has the only docs summary of the large-builds skill; the skill heading is in no docs page'
metadata:
  type: project
  modified: 2026-12-06
---

The large-builds rules are summarized in docs/agents.md, in the Coding and long builds bullet under "Working rules the routing guide sets". No docs page repeats the skill heading "Status reports for humans", so a grep of docs for that heading finds nothing. Why: a docs task that greps the heading to find the page finds none, and the summary bullet is the place to mention a new large-builds rule. How to apply: when a large-builds rule changes, update that bullet with one sentence, and check it with the docs tests.
