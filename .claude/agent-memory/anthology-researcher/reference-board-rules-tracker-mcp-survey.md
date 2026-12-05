---
name: 'Board rules research: tracker MCP surveys and fetch failures (2026-12-05)'
description: 'Where the board-rules research lives, which tracker MCP facts are solid, which pages failed to load'
metadata:
  type: reference
  modified: 2026-12-05
---

Full research is in .superpowers/sdd/2026-12-05-board-rules/research.md (types, templates, statuses, agent rules, tracker survey, 100-line draft rules, Kanbanica feature list).
Solid: GitHub MCP issue_write/sub_issue_write params, Atlassian Rovo supported-tools page, Asana V2 tools reference, GitHub closing keywords and sub-issue limits (8 levels, 100 per parent), Linear delegate vs assignee.
Weak: Linear MCP params (only third-party catalogs; 78 tools, save_issue merged create and update), Linear GitHub integration and status docs (linear.app pages return 404 or empty to WebFetch; use the .md variants listed in linear.app/llms.txt).
Atlassian atlassian.com/agile articles load only nav chrome in WebFetch; use support.atlassian.com or Scrum and Kanban guides instead.
Why: saves a re-fetch pass; Kanbanica tools were read from the session deferred tool list, not tested with writes.
