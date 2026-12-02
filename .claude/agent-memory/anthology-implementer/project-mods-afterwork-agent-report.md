---
name: 'After-work mod: agent.report has no worktree path; git facts decide the commit and tested gaps'
description: 'Where the after-work check gets the agent folder, the v2 status and shared lead HEAD, when the commit and tested gaps drop, slop part and map claims'
metadata:
  type: project
  modified: 2026-12-02
---

plugins/anthology/hooks/mods/afterwork.ts checks writer reports on agent.report. AgentReportInput carries agentId, parentAgentId, subagentType, provider, status, text and no path, so agentFolder() uses $.agent.list() cwd for the agentId, skipped when its realpath ($.fs.stat resolve) equals the session cwd or root. Why: the lead cannot guess a worktree from report text, and the session folder holds the lead own changes.
Git facts (audit fix E, 2026-12-02): worktreeState runs one git status --porcelain=v2 --branch (no --no-optional-locks, so a fresh worktree index gets refreshed once instead of a 415 ms re-read per report) and returns dirty plus head (the # branch.oid line, only a full hex sha). leadHead reads git rev-parse HEAD in the session cwd once per report through a LeadHead holder shared by slopGaps and the commit check. Rule: dirty keeps every gap; clean with a known head drops the no-commit gap; clean and head equal to the lead HEAD (agent changed nothing) also drops the tested gap; any unknown keeps the words-only result. Why: 13 of 14 real after-work blocks in the 2026-11-29 to 12-02 transcripts were these two gaps on diagnose-only, proposal or already-committed reports, each costing the lead a turn.
A block comes only from real gaps (commit, test evidence, attribution, uncommitted files, slop tells, slop waivers); the project map and leftovers are reminders that ride in a block and never raise one. The git pathspec is :(top) plus :(top,exclude).claude/agent-memory so a subfolder cwd still sees the whole tree and agent notes are ignored.
Slop part: the sha must be 40 or 64 hex digits, only exit 0 and 1 count, lines are matched against the CLI line formats and control characters become spaces. In afterwork.test.ts the engine routes git rev-parse and the binary to World.calls and World.slop, so the runs array counts status calls only; treeAt(oid, changes) in the test builds a v2 status answer.
Map claims: when MAP_ABSENT matches anywhere in the report, only $.fs.exists decides, walking up from the agent cwd to the first folder holding .git. Never test the leftover text against MAP_DEALT_WITH in that case.
Tests: see the mods container-runs note; a second on() for the same event does not reliably override the first, so give the world helper function or object fields instead of re-registering.
