---
name: 'Inbox mod spike (plugins/anthology-inbox): what the kit and engine needed'
description: 'Versioned $.store needs Claude Code 2.1.337; kit shapes for store, prompt.compose and tool.call of a registered tool; marketplace and CI pins'
metadata:
  type: project
  modified: 2026-12-06
---

plugins/anthology-inbox is a spike (PR to build, draft). Facts that cost rounds:
- $.store.get(key, { isVersioned: true }) and set with ifVersion exist from Claude Code 2.1.337; on 2.1.330 and 2.1.332 the call resolves undefined and validate type errors. The mod sets engines >=2.1.337. ci/claude-code pins 2.1.330, so test the mod in a container with npm install --prefix /tmp/cc2 @anthropic-ai/claude-code@2.1.337.
- In plugin test, a test hook beneath on store.get/store.set sees no isVersioned or ifVersion, but the call result is the hook value verbatim (versioned get: { value: { value, version } }; conditional set: { value: { isSet, version } }). Only one test hook per event, so mock.store cannot be observed; write own memory-store hooks to peek and to play another session.
- $.prompt.compose in a test needs the full input (model, promptModel, surfaces, tools, outputStyle, traits) or the plugin hook is skipped.
- A registered tool is answered by a plugin hook on tool.call with the matcher tool: mcp__<plugin>__<name> returning { result: text }; $.tool.call in a test reaches it. $.store is not on the test body $.
- claude plugin validate type-checks the module with its own settings: an import ending in .ts fails TS5097, so import ./model with no extension. tsc: lay declarations with scripts/mods-types.mjs from the 2.1.337 native binary, then npx -p typescript@5.9.3 tsc -p plugins/anthology-inbox.
- Marketplace: repo_layout.rs and ci.rs pin the plugin list (PLUGINS) and the plugin-validate matrix, so a new plugin is not listed in .claude-plugin/marketplace.json without changing those tests. The spike is not listed; it runs with claude --plugin-dir.
Why: so the next mod does not redo these probes.
