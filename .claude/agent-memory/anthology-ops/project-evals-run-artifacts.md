---
name: 'Evals run on build: where the results are'
description: 'evals.yml takes 16 to 65 min by run; smoke reasons and API errors are only in the evals-results artifact'
metadata:
  type: project
  modified: 2026-12-06
---

evals.yml run durations differ: run 47534251303 took about 65 min (15:06 to 16:11 UTC); run 47555192189 took about 16 min (18:41 to 18:57 UTC). Read the createdAt and completedAt timestamps; never quote a fixed duration. The job log cuts smoke reasons short and does not show per-run errors. Download the evals-results artifact into a new empty folder with gh run download RUN_ID --name evals-results --dir NEW_EMPTY_DIR. It holds result.json, smoke.json, report.html and aggregate-result.json under a timestamped folder. Per-run errors sit in result.json at cases[].arms.with[].error; the value is null when the API call did not error. Why: a 503 No available accounts from the inference gateway scores a run 0 and shows as a REGRESSION line, so check for API errors before reading regressions.
