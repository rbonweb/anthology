---
name: 'gh pr checks --watch rejects --json'
description: 'gh pr checks --watch cannot take --json; watch the run by ID and read buckets after'
metadata:
  type: feedback
  modified: 2026-12-06
---

gh pr checks N --watch --json name,bucket fails at once with usage text. Watch the CI run by ID instead: gh run watch <id> --repo rbonweb/anthology > /dev/null, then read gh pr checks N --json name,bucket. Why: --watch is text-only; --json is a one-shot read. Find the ID with gh run list --branch <head> --json databaseId,headSha,status after update-branch, matching the new head SHA.
