---
name: 'The "runs a string through <word>" refusal is Claude Code, not the guard'
description: 'Where the worktree-agent refusal text lives, and how it was proved not to be in this repo'
metadata:
  type: reference
  modified: 2026-12-06
---

A Bash call in a worktree-isolated agent is refused with "runs a string through <word>, which can't be verified to stay inside the worktree" when a word like eval or enable appears anywhere in the arguments. The text is not in crates/, plugins/ or atl/: it is built into the Claude Code binary (strings on the claude binary, then grep). The anthology guard (anthology guard hook, JSON on stdin) allows the same command, and crates/anthology-shell and crates/anthology-guard hold no enable rule at all. Why it matters: a report of a false guard refusal that quotes this text cannot be fixed by a repo change. Probe the guard with a JSON file on stdin first.
