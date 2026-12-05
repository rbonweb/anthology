---
name: 'Helper tool filter: rule spellings, what Claude Code honors, and why'
description: 'filter.rs and mcp.rs: path rules, measured Claude Code 2.1.332 behavior, path refusals, MCP subset sources'
metadata:
  type: project
  modified: 2026-12-05
---

crates/anthology-helper/src/filter.rs builds Claude Code permission rules. build returns Result and refuses a path the rules cannot hold: non-UTF-8, relative, the root, a dot part, or a character from the set of parentheses, brackets, braces, star, question mark, backslash, comma, space or any control character. This covers the folder, inputs, wrapper, key, private and run dirs, and both spellings of a link. Path rules are Tool(//abs/path/**).

Measured with a fake-API probe on Claude Code 2.1.332 (no key spend):
- mcp__* in --disallowedTools removes MCP tools.
- A bare tool name in permissions.deny removes the tool, as the flag does.
- Glob and Grep path rules do nothing; Read rules scope all three tools. An allow entry for Glob and Grep is still needed, or the tools are absent.
- A nested deny beats the parent allow for Read and for Edit (Edit covers Write).
- Read(**/.env) matches only below the cwd, so deny Read(//**/.env) and Read(//**/.env.*) too.

Read mode is scoped to the job folder, not bare tool names. The run folder is denied for Edit always, and for Read unless the inputs folder lives inside it; then settings.json, mcp.json, log.jsonl and brief.md are denied one by one. The wrapper and run dir may not sit inside the job or inputs folder.

crates/anthology-helper/src/mcp.rs reads only user scope and projects[repo] mcpServers of the Claude config file; local scope wins a name clash; the repo .mcp.json is never read. An OAuth entry shrinks to type and url. An unknown type is refused. write_subset removes any old mcp.json, creates it at 0600 and refuses a symlink.

Why: the filter is the helper engine safety, and each guard was proved by mutation. Host hulk stalled on rsync for about 20 minutes while several agents synced at once; local scripts/rust-test.sh in Docker ran the two test files in under three minutes, and cargo fmt -p anthology-helper works in it too.
