---
name: 'Evals: plugin eval passes only EVAL_* env; the guide sets model per task; atl needs a proven-read-only line'
description: 'Why guide cases, model-check, writer-memory-commit and atl-rewrite failed in evals after Nov 24, and how each is pinned'
metadata:
  type: project
  modified: 2026-12-05
---

claude plugin eval gives each case child only EVAL_* variables from the operator shell (probe with a SessionStart hook that prints env: ANTHOLOGY_HOST_MODE=full did not arrive, EVAL_X did, entrypoint sdk-cli, attended 0). So the export in scripts/run-evals.sh does nothing for the eval cases; the wrapper eval-seed.sh written by anthology-dev smoke --prepare-evals (crates/anthology-dev/src/smoke/evals_ws.rs EVAL_SEED_SH) sets ANTHOLOGY_HOST_MODE=full before the hook runs. Without it the guide cases (guide-present, guide-main-only) get no guide. Smokes use build_env, which sets it itself.
Since PR 432 the routing guide tells the lead to pass model per task, and haiku for small jobs; a model parameter beats the agent frontmatter. Any smoke that asserts an agent model or relies on a sonnet agent must say Do not pass a model parameter in its prompt (checked live: the lead then sends no model).
atl rewrites a line only when anthology perm classify proves it read-only or the user settings files allow it (PR 259); --allowedTools grants do not count. git -C dir status is refused (git global option), plain git status is proven. A smoke that expects an atl rewrite must use a plain proven line.
Why: all four showed up as red evals runs on build on 2026-12-05 and each looked like a model or flake problem. How to apply: when an eval case reads the guide, or a smoke checks an agent model, check these three first.
