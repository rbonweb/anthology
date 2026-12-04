---
name: 'How to audit a Claude Code session transcript'
description: 'Where the useful signals live in a session JSONL and its subagents folder'
metadata:
  type: reference
  modified: 2026-12-04
---

Copy the JSONL and its sibling session folder to /tmp first; live sessions keep growing (when the brief forbids writes, read in place).
Signals worth extracting with python3 -I or jq:
- type=user with origin.kind=human: typed messages. Messages typed while the lead is mid-turn arrive as attachment type queued_command, not as user lines; most corrections hide there. Their attachment.prompt is a string, or an array when the owner pasted an image: take only the text blocks, or the base64 image swamps the output and the text is lost.
- Drop human-origin lines whose text starts with task-notification, agent-message or command- tags: those are harness events, not owner words.
- attachment agent_ask_notice: a subagent waiting on a permission prompt (gives the tool_use id to look up in the subagent file).
- attachment hook_success / hook_system_message / hook_additional_context: which plugin version ran (guard.sh path in a hook error names the cache version), durationMs per hook, and what warnings showed. Counting anthology/anthology/<version> strings in the file gives the versions used.
- entrypoint and version on every line: sdk-cli or a host name means an app drove the session; cli or claude-vscode means a person.
- api-request lines reference api-request-blob hashes: that shows what was really sent, e.g. a hook context sent twice after resume.
- cost-state and assistant usage: cache_creation vs cache_read per call, for context-cost estimates. One assistant message is split over several lines with the same usage, so sum usage per message id or you overcount. The last cost-state line of a session is cumulative (totalCostUSD, totalDuration, totalAPIDuration with and without retries, per-model costUSD).
- subagents/*.meta.json: agentType, model actually used, worktreePath, description. Assistant message.model inside each subagent file confirms the real model. Line 1 of a subagent file is its brief; a last user line of Request interrupted by user means it was stopped. A last user line that is a tool_result of SubagentHandback is a normal finish, not a cut-off.
- To prove a checker or gate ran, list the tool_use Bash commands in the subagent file; grepping for GATE lines only finds the skill text the agent read.
- tool_result is_error text groups the friction (guard G0 blocks, worktree isolation refusals, Blocked sleep, Monitor InputValidationError, built-in rm safety check, anthology-mem refusals, auto-mode classifier denials). Pair each block with the next two tool calls to see the workaround. Exit-code errors from build tools also mention crate names such as slop or guard: match on the Blocked-by text, not on bare keywords. Worktree isolation refusals and sleep blocks are Claude Code built-ins, not Anthology hooks: grep the plugin cache for the text before attributing.
- Duration between tool_use and tool_result timestamps finds foreground waits and likely permission prompts. AskUserQuestion durations are owner response time.
- type=system subtype=api_error lines hold gateway failures (formatted text, retryInMs, retryAttempt); the gap from the owner message to the first assistant line is the stall. subtype=compact_boundary marks compactions. Several sessions typing the same text in the same minute, with an api_error at that minute, is a network blip, not a slow agent.
- User lines with wakeupSource or turnOrigin scheduled are cron wakeups (the large-builds 10-minute check); compare the next assistant text with the check prompt to count unchanged-status messages sent to the owner.
- Gaps between consecutive user/assistant lines of 20+ min inside a subagent file are agents idle until the lead sends a message; the lead gaps show whether it waited on the owner or on an agent. Line order is not timestamp order (queued lines): sort by timestamp before summing gaps, or active time goes negative.
- pr-link lines give PR repo and number per session; unique count shows PR sprawl. A project may hold its own memory notes (.claude/memory) that record the owner rules after a complaint; their mtimes date the complaint.
- Timestamps are UTC. The owner lives at about UTC+5:30, so a filter from 00:00Z cuts the first 5.5 hours of the owner local day; check the boundary slice before reporting.
- Project folder names start with a dash: prefix paths with ./ for grep, and use python for basename work. zsh does not word-split an unquoted variable: use ${=var} in a loop over argument strings.
- ugrep refuses long context regexes such as .{0,200} around a match; use jq select(tostring|test(...)) with input_line_number instead.
Why: the first audit (2026-11-22) lost time finding that queued_command and meta.json carry the key data; the 2026-11-23 audit needed entrypoint and blob references to judge host sessions; the 2026-11-28 design audit missed image-carrying owner messages until array prompts were handled; the 2026-12-02 audits hit the UTC boundary, split-message usage, keyword false positives, out-of-order queued lines and the built-in versus Anthology attribution of refusals.
Keep audit notes generic: a transcript can belong to another project, so record kinds of problems, counts and fixes, never names, paths, quotes or IDs.
- attachment invoked_skills (re-attached at every compaction) holds the skill text as first loaded: compare its length with the installed skill to see whether a long session runs stale rules (2026-12-04: a 14K snapshot against a 21K installed skill). Rules only in a skill are stale after a plugin upgrade; rules in the SessionStart routing guide are fresh on resume and compact.
- Several agents silent 15 minutes between two api-request lines at the same time, plus ssh or curl cannot-resolve errors in the same minute, is a network outage on the owner machine, not slow agents. Later api-request lines at 2 to 3 s steps are normal turns.
- Exit code 124 tool errors in a loop of equal commands are the prescribed timeout polls; count them and the model turns they cost, and check whether the owner asked what the timeout means.
- Human messages in this host (claude-vscode) can be array content with origin.kind human; also read attachment queued_command and queue-operation lines. A queued message that lands one second after a destructive tool call is a host race, not lead error.
