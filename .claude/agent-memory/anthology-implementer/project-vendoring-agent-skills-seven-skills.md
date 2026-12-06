---
name: 'Vendoring the agent-skills seven: one source per skill, conditional reads'
description: 'How the addyosmani/agent-skills skills were vendored, wired as conditional reads, and the traps (budget raises, 60-line cap, .vendor-cache self-scan, no eval graders for conditional reads)'
metadata:
  type: project
  modified: 2026-12-06
---

Seven skills from addyosmani/agent-skills (MIT, pin 0.6.19 = 57d90c8b) are vendored as seven sources in vendor/sources.json, one folder each under plugins/anthology/knowledge/<name>, all sharing vendor/licenses/addyosmani-agent-skills.txt (same repo slug, so licenses.rs counts go up per source, not per repo). AGENT_SKILLS_KNOWLEDGE in crates/repo-tests/src/repo.rs lists them.
Attribution is a patch that adds ATTRIBUTION.md (vendor/patches/<name>.patch, new-file hunk, the format vendor diff prints); vendor check then stays clean. The upstream text needed no change for us_english, docs or knowledge tests because plugins/anthology/knowledge/ is excluded from both.
They are wired only as conditional Startup lines (reviewer, architect, implementer, debugger, docs-writer). A conditional line needs no evals knowledge-agent graders, but it raises BUDGET by the largest conditional file: architect, implementer, debugger and reviewer rows moved in startup_budget.rs and tests/startup_budget.rs, and the dev.startup-budget golden needed a bless.
Reviewer and docs-writer were near the 60-line body cap, so new paths were joined onto existing conditional lines (regex allows "a, b and c, only when ..."). Worktree agents (implementer, debugger, docs-writer) cannot have plugin-eval cases, so evals/trigger-<skill>/ cases use the architect and reviewer.
vendor fetch and build populate .vendor-cache with every pinned repo; check_repo_self.rs scans it and fails on a HIGH in marketingskills. Delete .vendor-cache (literal path) before running repo-tests.
Why: the next vendored multi-skill repo repeats these steps; the first run failed only on the cache.
