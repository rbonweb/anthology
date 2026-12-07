---
name: 'Grep errors came from old prompt text; worktree path errors from absolute main paths in briefs'
description: 'Cause of the 2026-12 Grep-not-available and isolated-in-worktree errors, and where the fixes and pins live'
metadata:
  type: project
  modified: 2026-12-07
---

Grep: all agent calls of a Grep tool that the session lacks (54 errors) came from agent prompts before 3c4262e3 (2026-12-02), which said "or use the Grep and Glob tools". Agents spawned after that fix made zero such calls, so no new rule was needed; the Shell section is pinned in roster.rs (every_agent_has_the_same_shell_section, with a not-contains check on the old wording). Worktree errors: 15 refused Write/Edit calls from 8 agents came from lead briefs that said "Log at /abs/main-checkout/dist/x.md" (absolute path in the lead checkout); each agent recovered in one retry at its worktree path. Claude Code refuses writes outside the agent worktree but allows reads, so a read-only path in a brief is fine. About 55 more refusals were Bash git forms (git -C, cd to the shared checkout, git inside quoted text); the Shell section covers those. Fix: a Do bullet in the five worktree agents (implementer, debugger, docs-writer, ui-designer, specialist) plus a large-builds lead rule, pinned in roster.rs; each added 314 bytes, so the BUDGET rows in anthology-dev src and tests both rise. Scan method: parse the session jsonl and its subagents folder, match tool_result is_error blocks to the tool_use by id, and read agentType from each agent meta.json; skip api-request-blob lines, which duplicate tool_use text.
