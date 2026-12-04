---
name: 'Facts that shaped the 2026-12-04 attachable skills plan'
description: 'Subagents can call Skill on plugin skills; SubagentStart takes additionalContext; plugin eval refuses worktree agents; ui-designer body at 60-line cap'
metadata:
  type: project
  modified: 2026-12-04
---

Why: each fact decided a task in the attachable skills plan (.superpowers/sdd/2026-12-04-attachable-skills/plan-draft.md) and none shows from one file.
- On Claude Code 2.1.332 a roster subagent (architect) sees the plugin skills list, minus disable-model-invocation skills, and loads a plugin skill with the Skill tool.
- Claude Code hook declarations (extract with scripts/mods-types.mjs from the native binary) list SubagentStart with additionalContext and input fields agent_id and agent_type. Session start (SessionStart) never reaches subagents except after a compact, so per-agent context needs SubagentStart or a mod.
- Agent files ship inside the plugin and are shared by every project, so a per-project Startup line cannot be generated.
- claude plugin list --json gives installPath per plugin; marketplace list --json gives installLocation; list --json --available is about 2.4 MB and most official packs use git-subdir or url sources, so their folders are not in the marketplace clone.
- plugin eval refuses worktree isolation (evals_layout.rs), so worktree agents are tested by anthology-dev smokes; every eval case must load exactly the three plugins.
- ui-designer body sits at the 60-line cap (roster.rs MAX_BODY_LINES); a sentence for every agent goes on an existing Startup line.
- A new hook event needs edits in hooks.json, cutover_hooks.rs (event list), shims/statics.rs (whole hooks.json) and anthology-runtime tests/atl_install.rs (event names).
- The roster appears in anthology-core ROSTER, repo-tests repo.rs, smoke helpers.rs and tests/smoke.rs, startup_budget.rs BUDGET and its verbatim test, runtime session_start.rs AGENTS, evals_layout count, and the memory.sync golden.
