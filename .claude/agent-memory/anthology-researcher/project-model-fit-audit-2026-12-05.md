---
name: 'Model and agent fit audit (2026-12-05)'
description: 'Which model fits which subagent job, from 1,020 real dispatches over 5 days; lead mechanical share; Haiku cliff cost'
metadata:
  type: project
  modified: 2026-12-05
---

Window 2026-12-01 to 2026-12-05 (1,020 subagents, 32 lead sessions). List-price spend: lead 1326 USD (27 percent, 66 percent of all Opus spend), subagents 3570 (Sonnet 2865, Opus 678, Haiku 27). Lead turns: 52 percent orchestration, 28 percent mechanical (polling, merge pre-checks, probes), 20 percent reading. Opus first reviews match Sonnet on Critical rate (6.7 vs 6.8 percent) at 4x cost. Haiku on contract and schema plan tasks: 1.3 to 2x turns, 1.5 to 2.8x output, 35 to 57 percent cheaper; 57 percent of Haiku messages sat above the 100K price cliff (3.7x cost; logged 4.3x). One Haiku 5-file fix round failed and moved to Sonnet. 7 of 10 BLOCKED reports were the wrong-worktree harness fault, not capability. Expected saving of the proposed split: 15 to 20 percent of list spend. Why: use these as the baseline to re-measure after the Haiku-share rules (PR 432) and ops handoff land. Method: classifier 82 percent first pass, 95 percent on an untouched 20-sample; active minutes cap gaps at 5 min. Full report and scripts are in the repo under .superpowers/sdd/2026-12-05-model-fit/. Limits: no Sonnet lead, no same-target Opus vs Sonnet review, Haiku implementer n under 10.
