---
name: 'evals.yml dispatch cannot select cases'
description: 'evals.yml workflow_dispatch has only max_cost_usd, so a one-case rerun is not possible from dispatch'
metadata:
  type: project
  modified: 2026-12-06
---

evals.yml workflow_dispatch exposes only the max_cost_usd input (default 20). It has no filter for named cases or smokes, so every dispatch runs all 34 cases and all smokes, about 17 min and about 6 USD in total. Why: a flake recheck of one case costs a full run. Per-arm results live in result.json at cases[].arms.with[], each entry with score, passed, error and costUsd; the aggregate file has no per-case status field, so read score and passRate from aggregate-result.json cases[].aggregates. The gate line REGRESSION shows in the job log and names the case and both scores.
