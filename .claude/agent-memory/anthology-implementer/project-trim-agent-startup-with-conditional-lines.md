---
name: 'Trim an agent startup reading with conditional Startup lines'
description: 'How audit B cut six agents startup bytes, which pins move with a Startup list, and the 551-byte Shell cost'
metadata:
  type: project
  modified: 2026-12-02
---

The startup budget counts body + always files + only the largest conditional file. Moving a file from an always line to a conditional line (", only when|for|to ...", after all always lines) cuts the measured size and the roster still reads it on demand. A list change moves five pins together: crates/repo-tests/src/repo.rs expected_roster (knowledge = always, conditional in Startup order), crates/anthology-dev/tests/smoke.rs EXPECTED_ROSTER (always only), the BUDGET table in crates/anthology-dev/src/startup_budget.rs plus its verbatim copy in crates/anthology-dev/tests/startup_budget.rs, and evals/knowledge-<agent>/case.yaml for non-worktree agents (read, order and inorder graders per always file). docs/agents.md repeats the lists. Audit B (2026-12-02): the Shell and Memory rule additions cost 551 bytes per agent, so architect, debugger, implementer, scout and ui-reviewer rows were raised by 551; the 60-line body cap bit marketer, fixed by merging two conditional lines. Why: the lists are pinned in several places and one miss is a red CI job. Grep and Glob may be missing in a session; use grep in Bash.
