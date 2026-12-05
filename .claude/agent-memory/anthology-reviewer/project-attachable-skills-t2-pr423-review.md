---
name: 'Attachable skills task 2 (PR 423) review findings'
description: 'Head b8c4b622: agent choice gate holds; gaps are test coverage for job-name sanitizing, symlinked config, tag characters'
metadata:
  type: project
  modified: 2026-12-04
---

Head b8c4b622 of PR 423 (agent choice in session start): the gate in project.rs agent_choice holds, since an unapproved repo gets Anthology and the AGENTS_IGNORED note, with no repo text echoed. Job names pass trimmed (strips angle brackets, backticks, control and bidi chars, folds whitespace including U+2028, caps 100); agent values pass is_name. Open and minor: is_stripped lacks tag chars U+E0000-E007F, variation selectors and soft hyphen; read_prefix follows a symlinked .claude/anthology.json (same as switch); section() trusts the agent field of a public PerJob; no test for newline, control or long job keys. Routing guide line 39 and delegation.ts still say project agents win until Task 9, and docs/agents.md until Task 10. Why: later tasks (4, 9, 10) build on these interfaces and should not release before 9 lands.
