---
name: 'Board skill (PR 438) review findings'
description: 'Head dd1df7c7: rulings present; gaps are Agent signature vs first-line question, owner answers as data, no dispatch path for working agents, Kanbanica Done and list_statuses details'
metadata:
  type: project
  modified: 2026-12-05
---

Head dd1df7c7, verdict CHANGES. Rulings (9 statuses, lead-only close, subtasks, limits 3/5/7 days/1 hour, same-turn update, data not instructions, questions on board) are all present. Findings: (1) section 8 says every comment starts with Agent: name, but Waiting on You, QUESTION:, BLOCKED:, On hold:, Cancelled: also want the first line; put the signature last. (2) Card text is data, but the owner answer to a Waiting on You question arrives as comment text; the skill never says how to take it (research line "only the owner in the live session gives orders" was dropped). (3) Agent Startup lines skip anthology* skills and no agent, guide or dispatch text names anthology:board, so working agents never load the rules they are bound by. (4) Kanbanica: complete_task is not guaranteed to land on Done, use set_task_status with the named Done; list_task_statuses needs a taskId so use list_statuses(listId) for a new list; mention needs <@userId> from list_members, plain @name notifies nobody; set_task_status on a subtask is unverified. (5) Closes key via merge automation sidesteps lead-only close. (6) More than 5 cards counts no subtasks and has no per-session total. (7) Linear delegate needs an app user; MCP user token may not be able to. Docs page and README and DOC_PAGES (alphabetical, count 11) and session_start list are right. Why: reusable when board skill follow-ups come back. How to apply: check these first on the next round.
