---
name: 'Attachable skills task 5 (PR 425) review findings'
description: 'Round 1 at 9190e285, round 2 at 7159b5f7: C1 and most gaps closed; digest hashes facts not bytes, manifest binaries key unflagged'
metadata:
  type: project
  modified: 2026-12-05
---

Round 1 (9190e285): attach gate missed dependencies, monitors, lsp, bin, custom skill paths, 200-name cap; detach and argv handling held.
Round 2 (7159b5f7): dependencies, runs_code list, whole-pack walk (5000 entries, depth 16, symlink or odd entry or non-UTF-8 name counts as hooks, top .git skipped), manifest oversize or unparsable flags hooks and mcp, custom paths contained, duplicates merged, 64-hex digest, anthology-prefix attach refusal, setsid plus kill_group on timeout all hold.
Still open: (1) digest is SHA-256 of the facts object (names, descriptions, flags, dependency names), not of file bytes or the marketplace entry source/ref/version, so a hook command or a remote source can change under the same digest, and the agent can read the digest and confirm itself. (2) manifest key binaries (sha256-pinned files fetched into bin/ at install, in the Claude Code 2.1.332 schema) is not in runs_code and bin/ does not exist at inspect time. (3) frontmatter check misses a double-quoted key split with backslash-newline (unverified against the YAML parser); flags prose like git hooks: x. (4) dependencies are listed by name only, not inspected. (5) no process-group kill after a normal exit, parent killed by signal leaves claude running. gh pr checks 425 reported no checks.
Method: git show of head, strings of the claude binary for the frontmatter regex and manifest schema keys (Caskroom binary, grep -a -o). Why: later fix rounds and the Task 6 skill text should be checked against this list.
