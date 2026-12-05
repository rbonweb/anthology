---
name: 'Helper tool filter: rule spellings and why read mode is path-scoped'
description: 'filter.rs and mcp.rs facts: // path rules, both link spellings, read-mode scoping, MCP subset sources'
metadata:
  type: project
  modified: 2026-12-05
---

crates/anthology-helper/src/filter.rs builds Claude Code permission rules. Path rules are Tool(//abs/path/**): a slash plus the absolute path plus /**, for the given spelling and the canonical one (macOS /tmp is /private/tmp), deduplicated. Key and private folders are denied under both spellings too. Read mode gets Read, Glob, Grep scoped to the folder (and the inputs folder), not bare tool names: a bare Read would let a worker read any file outside deny rules and send it to the provider. Disallowed list holds Bash, Edit, Write, NotebookEdit in read mode and mcp__* or Skill when none is named. mcp.rs reads only the user-scope and projects[repo] mcpServers of the Claude config file, never the repo .mcp.json, and reduces an OAuth entry to type and url. Why: the deny-first filter is the helper engine safety; mutating each guard turned a named test red (checked at Task 13).
