---
name: 'anthology skills: surface, exit codes, fail-closed inspection'
description: 'JSON and exit codes of anthology skills, why inspection fails closed, copied helpers, mutation checks run'
metadata:
  type: project
  modified: 2026-12-04
---

anthology skills (crates/anthology-runtime/src/packs.rs, CLI crates/anthology-cli/src/cmd/skills.rs) design facts from Task 5. Why saved: Tasks 6 to 10 and any later change to pack handling build on them.
Surface: list, find, inspect, attach, detach; stdout is one JSON object (json PY_DEFAULT, one line); errors are {"error": ...} on stdout with stderr empty; exit 0 done, 1 claude failed or missing or nothing to detach or pack not found, 2 usage or ambiguous name (stdout also holds choices), 3 attach needs confirmation (stdout is the inspect object plus confirm). A pack's skills are objects {name, description}; agents are name strings.
packs.rs copies a few small helpers from project.rs (read_prefix, names_in, is_name, the character strip) instead of making them public, because the agent-choice task edits project.rs in parallel; fold them together later if that task has landed.
Fail-closed inspection: a plugin.json longer than 64 KiB counts as holding hooks and MCP servers, an unparseable one is searched as text, and a frontmatter that does not end inside the first 8 KiB counts as declaring hooks. Without these a pack could hide a hook behind padding. Marketplace entries with inline hooks or mcpServers keys also need confirmation.
Mutation checks that were run (delete the guard, a test goes red): the marketplace-clone containment check, the detach scope filter, the confirmation gate, the project filter in list, the anthology filter in find, name validation, the manifest size cap and the open-frontmatter rule. Each is pinned by tests/packs.rs.
Default runner: PackDeps::default reads CLAUDE_BIN from the process environment; the closure seam takes (args without the program, folder). Tests use a fake that records argv and returns canned JSON.
