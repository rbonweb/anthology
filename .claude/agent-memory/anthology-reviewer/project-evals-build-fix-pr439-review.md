---
name: 'Evals build fix (PR 439) review findings'
description: 'Head 1d0aa043: fixes sound and tests fail without them; CHANGES for rustfmt in smoke_ev1b.rs, stale HOST_MODE comments, baseline risk for knowledge and route cases'
metadata:
  type: project
  modified: 2026-12-05
---

Head 1d0aa043 (code commit d281467f), range origin/build...1d0aa043. Verdict CHANGES, one blocker.
Blocker: rust-lint CI job fails on rustfmt in crates/anthology-dev/tests/smoke_ev1b.rs (the new eval_seed_wrapper test: the write_text probe line and the assert_eq line need wrapping). Fix is cargo fmt. The other fixes held.
Fix 1 (model-check, writer-memory-commit): the Do not pass a model parameter wording keeps the smoke test intent (frontmatter model reaches the transcript; implementer own memory-commit rule). Guide line in plugins/anthology/templates/routing-guide.md says pass model per task, never the agent own, so the lead override is by design; the smokes now cover only the no-override path. Gap: no smoke covers a haiku implementer writing memory, the path the guide promotes for small exact-spec tasks.
Fix 2 (atl-rewrite): crates/anthology-cli/src/cmd/perm/words.rs:353 refuses a git global option, so git -C dir status is never proven read-only. Plain git status is. Test asserts the prompt has no git -C, so it fails on the old prompt.
Fix 3 (EVAL_SEED_SH export): the wrapper runs before each SessionStart hook of anthology and anthology-guardrails only. evals/baseline.json was recorded 2026-11-22, before the host predicate (2026-11-24, 593b952f), so full mode restores the baseline conditions. The new wrapper test fails without the export (probe reads unset or empty). Residual risk: the guide now says pass model per task and haiku for lookups, so knowledge-* and route-* evals may see a lead that passes haiku; route graders only match subagent_type, knowledge graders check read order. Confirm on the next evals run. The anthology-superpowers SessionStart is not wrapped, so its intro stays off in evals (unchanged since 11-24).
Stale text: scripts/run-evals.sh comment above export ANTHOLOGY_HOST_MODE=full, the comment on evals_run_in_full_host_mode in crates/repo-tests/tests/evals_layout.rs, and DECISIONS.md line 1108 (The evals set it) still say the export reaches the cases. It does not; claude plugin eval passes only EVAL_* to children. The export line is pinned by that test, so reword comments and keep the line.
Why it matters: the false comment caused this regression. How to apply: when judging eval env changes, check which process the variable reaches.
