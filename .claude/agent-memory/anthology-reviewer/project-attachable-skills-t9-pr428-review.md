---
name: 'Attachable skills task 9 (PR 428) review findings'
description: 'Head 8249eef2: guide 4497 of 4500, FLOOR_LINES intact; per-job job text now sits before the data framing and is free prose up to 100 chars'
metadata:
  type: project
  modified: 2026-12-05
---

PR 428 at 8249eef2. Held: guide 4497 chars (cap 4500 set by owner 2026-12-04, 3 spare), all 7 FLOOR_LINES starts still match, 14 roster ids in guide and AGENTS, specialist row sits right before security scan, coordinator text 391 of 400, delegation.ts and its tests and docs/mods.md agree, docs/agents.md matches the new section order. Plan wording differs on purpose: no other agent covers (test_personal_index_is_below_the_guide bans the word above) and Skill missing for a job. Open: (1) project.rs section() now puts the per-job lines before FRAMING, so a job key (free prose, 100 chars, 12 pairs, only angle brackets, backticks, control, bidi and tag chars stripped) is no longer framed as repo data; gate is repo_approved, which keys on the remote URL and is not content-bound, so a later commit or a PR branch checked out under an approved remote changes the map with no new approval or note. Fix idea: limit job to a short label charset or quote it, and say in CHOICE_PER_JOB that jobs are repo labels. (2) agent value is shape-checked only, not checked to exist and not barred from anthology: or built-in names, so a map can route jobs to a repo-authored agent that carries none of the Anthology safety text. (3) agent_choice reads repo_dir(cwd) but approval uses git toplevel, the T3 mismatch. (4) docs/agents.md still says anthology.json holds boolean keys. Why: reuse for Task 10 docs and any later change to the agent choice section.
