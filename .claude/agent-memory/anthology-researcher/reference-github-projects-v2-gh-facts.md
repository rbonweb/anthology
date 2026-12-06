---
name: 'GitHub Projects v2 and gh CLI facts (read 2026-12-06)'
description: 'Verified limits, scopes, gh gaps and issue-status preview for the GitHub tracking plan; full report was /tmp/gh-projects-research.md'
metadata:
  type: reference
  modified: 2026-12-06
---

Facts verified against docs.github.com and local gh 2.106.1 help on 2026-12-06:
- gh project needs scope project (or read:project); without it gh prints missing required scopes [read:project]. Grant: gh auth refresh -s project.
- item-edit by name (--url --field --value) since gh 2.97.0 (2026-07-31); older gh needs node IDs. One field per call.
- field-create types: TEXT, SINGLE_SELECT, DATE, NUMBER only. No gh command edits Status options or views. GraphQL has create/update/delete view and updateProjectV2Field (options overwrite; pass existing ids). Built-in workflows cannot be created or enabled by API (only deleteProjectV2Workflow).
- Limits: 50,000 items incl. archive; 50 fields; auto-add 1 workflow on Free, 5 Pro/Team, 20 Enterprise, one repo each, no backfill.
- Defaults: closed and merged set Status Done. Board columns must be single select or iteration, never labels.
- GITHUB_TOKEN cannot access projects. Fine-grained PATs cannot reach user-owned projects; use classic PAT project+repo or a GitHub App for org projects.
- Link project to repo requires same owner; items may come from any owner.
- Issue statuses (public preview 2026-11-23, rolling out gradually): Backlog, Todo, In progress, In review, Done, Not planned, Duplicate; REST status param, GraphQL setIssueStatus; sync to project Status by name, same owner only; no gh flag in 2.106.1.
Why: the GitHub tracking plan weighs labels vs a Projects board; saves a re-verify pass.
