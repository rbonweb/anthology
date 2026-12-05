---
name: 'Attachable skills task 6 (PR 427) review findings'
description: 'Head ba484d72: consent flow text and smoke hold; open gaps are unquoted pack names, data rule scope, dependency inspect failures'
metadata:
  type: project
  modified: 2026-12-05
---

Head ba484d72 (T6 on T5): SKILL.md pins explicit-request, --confirm with the digest, ask again after a refused digest, attach-only-checks-the-named-pack. Smoke skill-packs runs attach, exit 3, wrong digest, confirm, list, detach; env is built from scratch (HOME and CLAUDE_CONFIG_DIR in a TempDir, env_clear), so the real config is untouched. cli-syntax CI job passed with the smoke at this head.
Open: (1) SKILL.md steps 3-5 give no quoting or name rule for pack, and anthology clean() keeps ; $ | & in dependency names, so inspect of a dependency is a shell injection path from pack data. (2) data rule names list, find, inspect only, not the attach exit-3 object that carries skills descriptions. (3) no text for a dependency inspect that fails, is ambiguous, or has its own dependencies. (4) duplicate_entries forces exit 3 but is not in the list of keys to show. (5) cli-syntax.sh skips building anthology-cli when ANTHOLOGY_DEV is set and ANTHOLOGY_BIN is not. (6) stale comments in ci.yml cli-syntax job and CONTRIBUTING.md cli-syntax row.
Why: check these in the next round and in Task 10 docs.
