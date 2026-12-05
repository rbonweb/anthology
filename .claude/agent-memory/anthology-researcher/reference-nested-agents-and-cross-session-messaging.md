---
name: 'Nested agents and cross-session messaging (measured 2026-12-05)'
description: 'Claude Code 2.1.332: nested model rules, Agent hook input and updatedInput, main-to-nested SendMessage, crossSessionInbound, guard and Bash gate'
metadata:
  type: reference
  modified: 2026-12-05
---

Measured on claude 2.1.332 with throwaway agents in a /tmp project, headless -p, Anthology plugins loaded. Full write-up (git-ignored scratch, may be gone): .superpowers/sdd/2026-12-05-nested-agents/research.md.
1. Nested agent with frontmatter model haiku under a sonnet parent runs haiku; with no model field it runs the PARENT model, not the main one. An Agent call model param beats frontmatter. Agent tool is present unless disallowedTools: Agent (all 14 Anthology agents set it on line 5; roster.rs test_disallowed_tools pins it).
2. PreToolUse on Agent: subagent callers carry agent_id and agent_type in hook input; no depth field (spawnDepth and parentAgentId only in the subagent transcript meta.json). hookSpecificOutput updatedInput (with permissionDecision allow) rewrote model and subagent_type on a nested call. Agent(type) allowlists are ignored in subagents, so a hook is the only type guard. dispatchcheck.ts skips agentId calls today.
3. Main session can ListAgents (flat list of nested agents, ids, plus the owner other live sessions as Peer sessions) and SendMessage a depth-2 agent by id mid-run; delivered as a coordinator message.
4. Cross-session: crossSessionInbound (managed, then --settings, then user; project or local only if stricter) beats permission-mode defaults; owner user settings already set accept; --settings refuse or hold overrode it; sender gets success then a later delivery notice. Default (unset) mode mismatch not measured. Guard does not block SendMessage or ListAgents (ListAgents is in ANTH_READONLY; SendMessage goes to the binary and passes).
5. Headless nested haiku Bash: echo ran, claude --version got This command requires approval even with project allow rules; ran under --dangerously-skip-permissions. Cause (atl hook?) not isolated.
Why kept: owner wants Sonnet agents to hand small work to nested Haiku and the lead to reach nested agents. Recheck when the CLI version moves.
