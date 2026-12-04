---
name: 'Model and token cost audit (2026-12-04)'
description: 'Where Anthology tokens went by model and role in 4 days, and the method to repeat it'
metadata:
  type: project
  modified: 2026-12-04
---

Window 2026-12-01 to 2026-12-04, four projects: 12.2B tokens, Haiku 0.6 percent, Sonnet 78, Opus 21. Lead is always Opus: 11 percent of tokens, about 27 percent of cost. Cache reads are 97 percent of tokens and about 61 percent of cost, so turn count times context size is the lever. About 35 percent of lead messages ran only mechanical commands. Scout was spawned 2 times in 620 lead spawns. Method: dedupe assistant lines per message id; role from subagents meta.json; meta model is the alias the lead passed (resolved id when none); join meta toolUseId to the lead Agent tool_use. Cost rates calibrated from logged costUSD in cost-state lines: about 2.9 Opus, 1.32 Sonnet, 0.42 Haiku dollars per million input-equivalent tokens (weights in 1, cache write 1.25, cache read 0.1, out 5). Why: repeat the audit after the ops-agent change to see whether lead mechanical turns drop. Full report is in the repo under .superpowers/sdd/2026-12-04-session-audit/models.md.
