---
name: 'PRs 485 and 487 CI red on real test failures (2026-12-07 chain 2)'
description: 'Agent text change breaks startup-budget golden; changelog fragment text with python3 breaks cutover_docs'
metadata:
  type: project
  modified: 2026-12-07
---

PR 485 (head 1beaf196, run 47771760904): rust-test-linux-shard all-replay and plain-replay fail on golden_replay::dev_startup_budget; the agent text grew so the startup-budget output for debugger, docs-writer and implementer differs from the python golden under port/difftest. PR 487 (head 9f8ca34e, run 47771180052): after_the_cutover_python_is_mentioned_only_where_allowed fails because changelog.d/anthology-guardrails/10-g0-session-audit.md line 1 mentions python3. Both are real, not flakes. Why: a changelog fragment or agent text can trip repo-tests, so check cutover_docs and the startup-budget golden before opening such a PR. Ops does not fix code, so the chain stopped and the lead was told.
