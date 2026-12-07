---
name: 'plugin eval run count: the CLI flag overrides the case, score is the mean'
description: 'How runs, score and passRate work in claude plugin eval, and where a 503 shows in result.json'
metadata:
  type: project
  modified: 2026-12-06
---

In claude plugin eval (2.1.332) the runs flag overrides every case runs value (help text: default case.runs ?? 3), so scripts/run-evals.sh must pass no run count or a case runs: 3 does nothing; evals_layout.rs pins that. A case aggregates.score is the mean of its run scores and passRate is the share of runs with score >= 1; compare in eval_baseline.rs reads only the mean and is exact (tolerance 0), so one failed run in three scores 0.667 and still fails a 1.0 baseline. Per-run results are at cases[].arms.with[] with score, passed, error, costUsd, durationSeconds. The four guard cases cost about 0.003 USD and 6 to 10 s per run. Why: found by reading the help string in the claude binary with grep -a; no live run was needed.
