---
name: 'Helper Console ids as a plugin option: how the value reaches the helper'
description: 'userConfig console_provider_ids, hook-only env var, sync into helper own files, and the traps'
metadata:
  type: project
  modified: 2026-12-06
---

The Anthology plugin declares userConfig console_provider_ids (string, comma separated) in plugins/anthology/.claude-plugin/plugin.json. Claude Code saves it under pluginConfigs in the user settings.json (user or managed scope only) and exports CLAUDE_PLUGIN_OPTION_CONSOLE_PROVIDER_IDS to hook processes only. Commands run through the Bash tool never get it, so the SessionStart step in crates/anthology-runtime/src/session_start.rs calls anthology_helper::plugin_option::sync, which writes only the helper files plugin-ids.json and config.json connections under the helper folder. Why a second file: setup runs in Bash, so it reads the synced ids from plugin-ids.json, and it must work before config.json exists. A plugin option marked multiple is not shown as a row in /config, so the field is a plain string. Unset option: nothing is written (the list stays as last synced). Bad id: one session-start note, nothing synced. The connections add, remove, move and discover --add commands refuse while plugin-ids.json holds ids. Tests: crates/anthology-helper/tests/plugin_option.rs pins idempotency by inode and mtime, and pins that no settings.json is written. The shared config lock now lives in anthology_helper::config::lock; the CLI config_lock.rs delegates to it. The change takes effect at the next session start, not in the running session.
