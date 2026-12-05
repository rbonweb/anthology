---
name: 'Claude Code 2.1.332: Bash tool process groups and how settings merge in -p runs'
description: 'A group kill misses Bash tool children; run settings beat user and project scalars but allow rules and hooks still merge'
metadata:
  type: project
  modified: 2026-12-05
---

Measured with host claude -p against a fake endpoint, Dec 2026. Why it matters: the helper engine in crates/anthology-helper/src/claude.rs and settings.rs is built on it.

Process groups: the Bash tool runs each shell in a process group of its own, in the worker session. Killing the worker group (sys::kill_group) leaves a running sleep. pgid::groups_below collects the groups of the worker tree and session mates before the kill, and the engine kills those too. A standalone sleep 300 is refused by Claude Code itself; probe with echo start; sleep 300; echo end.

Settings merge: the --settings file beats user and project scalars (defaultMode bypassPermissions in either stays default; base URL, model and apiKeyHelper overrides lose). Allow rules and hooks merge: a user settings allow of Bash is honored, a project allow is ignored with a stderr line while the workspace is untrusted, but project hooks still run. Deny rules win over every allow. A user who allows Bash widens a job that has a test wrapper; without a wrapper the engine denies bare Bash.

Rules: a deny on **/.claude/** also denies a job folder under <repo>/.claude/worktrees, so deny only the config paths (settings*.json, hooks, commands, agents, skills, plugins) and .claude.json. The permissions keys defaultMode default and disableBypassPermissionsMode disable print no forced-mode line. Emptying proxy, SSL_CERT_FILE, NODE_EXTRA_CA_CERTS and NODE_OPTIONS in the run env still lets TLS to opencode.ai work (a bad key gives 401).
