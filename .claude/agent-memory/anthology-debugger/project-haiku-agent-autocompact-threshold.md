---
name: 'Haiku agents compact at 40K tokens: keep their startup small'
description: 'Why docs-writer hit a compaction loop with CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50, and how to measure it'
metadata:
  type: project
  modified: 2026-12-06
---

The haiku agents (ops, scout, docs-writer) set autoCompactWindow 100000 in frontmatter. Claude Code applies it to a subagent as a ceiling: effective window 80000 (100000 minus 20000), and with CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50 it compacts at 40000 tokens. A subagent starts at about 19-22K tokens (system prompt, tools, skill list), so about 18K tokens (70 KB) are left. A main-thread --agent run is not capped (effective window 980000), so reproduce through the Agent tool: claude -p with a prompt that names the agent, --debug-file, and grep "autocompact:" lines for level=compact and effectiveWindow=80000. A docs job that read caveman, documentation and humanizer plus two small files was at 41K tokens and compacted four times in a minute. Frontmatter skills: preloads load at start and again after a compaction; the agents now load such skills with the Skill tool when the job reaches them. scripts/dev.sh startup-budget counts body + always files + largest conditional + preloads, so the vendored conditional (ux-microcopy 35 KB) keeps docs-writer at about 51 KB although its start load is about 15 KB. Why: the loop is invisible in the agent output, only the debug log shows it.
