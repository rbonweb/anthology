---
name: 'evals.yml does not start on a push to build'
description: 'evals.yml runs only on a weekly cron and workflow_dispatch, so a build push needs a manual dispatch'
metadata:
  type: project
  modified: 2026-12-06
---

evals.yml triggers: schedule (weekly, Tuesday 05:41 UTC) and workflow_dispatch with input max_cost_usd (default 20). A push to build starts no evals run. After a build push, check gh run list --workflow evals.yml --branch build --limit 3; if no run has the pushed headSha, start once with gh workflow run evals.yml --ref build. Why: the lead expects a push-triggered run, and none happens.
