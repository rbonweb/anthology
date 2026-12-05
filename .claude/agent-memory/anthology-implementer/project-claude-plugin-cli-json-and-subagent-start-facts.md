---
name: 'claude plugin CLI JSON shapes and SubagentStart facts (Claude Code 2.1.332)'
description: 'Measured shapes of plugin list/install/uninstall --json, project vs local scope, installCount, and what a SubagentStart hook receives'
metadata:
  type: project
  modified: 2026-12-04
---

Measured on Claude Code 2.1.332 in the attachable-skills Task 1 spikes (fixture: crates/anthology-runtime/tests/data/skill-packs) and re-checked in Task 5. Why saved: Task 5 (anthology skills, crates/anthology-runtime/src/packs.rs) parses these outputs and Task 3 (SubagentStart hook) relies on them.
claude plugin list --json is a bare array. A project or local entry holds: id (name@market), version, scope (project|local|user), enabled, installPath (a copy under the config folder plugins/cache, not the source), readFromFolder (the source folder), projectPath (canonical, so /private/tmp on macOS), projectEnabled. Another repo lists the same install with its projectPath and enabled false: filter by projectPath (canonicalize both sides). Builtin entries (id ending @builtin, scope user) are in the list too.
claude plugin list --json --available is an object {installed: [...], available: [...]}, not an array; installed entries have the same shape as plugin list entries. An available entry holds pluginId, name, description, marketplaceName, source (string or object) and sometimes version and installCount. A local fixture marketplace has no installCount, but entries of the official marketplace often do (not all), so sort by installCount descending with a missing value as 0, then pluginId. The reply is large (about 4000 entries, 2.4 MB on the owner machine): give the runner no small output cap.
claude plugin marketplace list --json is an array of {name, source, path, installLocation}.
install and uninstall --json print one line: {command, outcome, plugin, pluginId, scope, message}. Uninstall of a pack that is not installed at that scope exits 1 with outcome failed and failureCode not_installed. Project scope writes enabledPlugins in .claude/settings.json; local scope in .claude/settings.local.json. Uninstall leaves an empty enabledPlugins object.
claude -p with a variadic option such as --allowedTools swallows a trailing prompt: put the prompt after a double dash.
SubagentStart hook input: session_id, transcript_path, cwd, prompt_id, agent_id, agent_type, hook_event_name. agent_type is anthology:implementer and anthology:scout (plugin prefix included). cwd is the agent worktree for an isolation: worktree agent and the lead folder for the others. additionalContext reaches the subagent and shows in its reply.
A plugin skill loaded from --plugin-dir is named plugin:skill (fixture-pack:fixture-greeting) and a subagent can call it with the Skill tool.
