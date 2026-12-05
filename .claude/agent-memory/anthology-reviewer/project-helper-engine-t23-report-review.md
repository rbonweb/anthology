---
name: 'Helper engine task 23 (helper report) review findings'
description: 'Head 6347df56: brief holds; CHANGES for default 30 days vs spec 7, monthly meter reset, record window shared with quota entries'
metadata:
  type: project
  modified: 2026-12-06
---

Review of crates/anthology-helper/src/report.rs at 6347df56. Brief interfaces and the four named tests hold; extra Report field unknown_cost_jobs is justified by R5. Pass-rate filter uses record status done or failed, so quota and unavailable entries (all stored as Outcome::Failed by run.rs finish) stay out of rates. Findings: (I1) CLI default is 30 days but spec section 8 says weekly measurement, last 7 days. (I2) go_monthly_points is last minus first monthly_pct, so a month reset inside the period gives a negative figure; a 30 day window nearly always spans one. (I3) record::trim keeps 50 entries per model and mode including quota and unavailable ones, so they evict ran jobs and the text claim last 50 jobs that ran it is false; fix belongs in record.rs. Minors: float noise in points text, canary seeded only in go-usage.jsonl, partial-cost jobs (retry crashed) not counted unknown, Jobs line omits gate refusals (attempts 0 are never recorded). Implementer concern about retry-time connection failure counting against the model is a non-issue: a retry only follows a failed first run, so it is not a first-run success either way. Why saved: later tasks (21, 22, 24) and the weekly report reuse these inputs.
