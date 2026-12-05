---
name: 'Attachable skills task 5 (PR 425) review findings'
description: 'Head 9190e285: attach gate misses dependencies, monitors, lsp, bin, custom skill paths, 200-name cap; detach and arg handling hold'
metadata:
  type: project
  modified: 2026-12-04
---

Head 9190e285 of PR 425 (anthology skills): argv handling, source containment (plugin_dir canonicalize + starts_with), detach scope and projectPath filter, entry-level inline hooks and mcpServers all hold and have tests. Open: inspect_dir never looks at plugin.json or entry dependencies (Claude Code auto-installs same-marketplace dependencies at install, so a clean pack can pull in a hooked one); monitors, lspServers, bin, workflows not flagged; custom skills or commands paths and commands/ not scanned; names_in takes 200 entries before sorting with no fail-closed flag; declares_hooks matches only a bare hooks: line (quoted key and flow mapping miss); unparsable manifest falls back to a text search that misses escaped keys and UTF-16; is_ours hides anthology-named packs from any marketplace; --yes is advisory. dumps uses ensure_ascii so hidden Unicode in descriptions arrives escaped. Method: read via git show of the head, Claude Code docs for component types (plugin manifest reference, marketplace reference, dependencies page). Why: Task 6 skill text and any fix round should be checked against this list.
