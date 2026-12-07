---
name: 'Reindex agent MEMORY.md by roster name'
description: 'anthology-mem reindex --agent takes the roster name; --repo rewrites only the repo index'
metadata:
  type: project
  modified: 2026-12-06
---

Regenerate an agent index with anthology-mem reindex --agent <roster>. The roster name is the short name (ops, reviewer), not the folder name. --repo rewrites only .claude/memory/MEMORY.md, not the agent-memory indexes, so it does not pick up notes added under .claude/agent-memory/. Why: a build sync that adds notes under two agent folders needs both indexes rebuilt; --repo alone leaves them stale.
