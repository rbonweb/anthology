---
name: 'Mods: rewriting an Agent tool call and annotating its result'
description: 'tool.call on Agent: rewrite by passing a copy to next, add a note via context, test kit takes one engine per test'
metadata:
  type: project
  modified: 2026-12-04
---

hooks/mods/dispatchcheck.ts hooks tool.call with matcher { tool: 'Agent' }. To change the input, pass a copy to next (delete the key to drop it; cast the copy through unknown to typeof e, since the Agent model field is an enum in the real tool types). To add a line the model reads after the result, return { ...r, context: [...(r.context ?? []), note] } and leave a deny alone. Its own file-reading helper reads $.plugin.root/agents. In tests/mods, call engine(on) once per test: a second engine in the same test adds hooks beneath the plugin and the first one answers, so loop with one test() per case instead. Why: both cost a failed run in task O of the session audit (Docker run of ci/jobs/mods.sh, grep the output for (fail) because it is very long).
