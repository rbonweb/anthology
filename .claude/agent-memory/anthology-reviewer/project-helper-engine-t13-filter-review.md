---
name: 'Helper engine task 13 (tool filter, MCP subset) review findings'
description: 'Head 86f31c59: spec holds; gaps are unvalidated path characters, Read-only deny rules, run dir and wrapper not protected, deny list of tool names goes stale'
metadata:
  type: project
  modified: 2026-12-05
---

Review of crates/anthology-helper/src/filter.rs and mcp.rs at head 86f31c59 (base b1fe8462). Spec items all present. Findings: (1) path_globs and the wrapper rule use to_string_lossy and no validation, so a non-UTF-8 or bracket or backslash path makes a deny rule that does not match (fails open), and a star or question mark widens an allow rule; fix is to refuse such paths, not escape. (2) deny_rules hold only Read for key and private dirs, so Edit and Write are open when those sit inside the job folder; inputs dir (never change) and the wrapper are not Edit-denied when nested in the folder; the run dir with mcp.json and settings is not Read-denied. (3) ALWAYS_OFF is a name list; Claude Code 2.1.332 added 12 tools by default, so use the --tools built-in allow-list plus an init tools check in Task 17. (4) Rule spellings mcp__*, Glob(...) and Grep(...), and relative **/.env outside cwd were never run against Claude Code; Read rules are what cover Glob and Grep, Edit rules cover Write. Why it matters: the filter is the engine main safety layer and its tests only compare strings built by the same format call. Read-mode path scoping by the implementer is right: a bare Read would reach the Claude config file with MCP header secrets.
