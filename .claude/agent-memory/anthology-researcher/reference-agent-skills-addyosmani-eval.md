---
name: 'addyosmani/agent-skills evaluation (2026-12-04)'
description: 'What the agent-skills pack holds, how it fits Anthology, and which skills to vendor'
metadata:
  type: reference
  modified: 2026-12-04
---

Repo addyosmani/agent-skills, MIT (Copyright 2025 Addy Osmani), about 122k stars, weekly releases (0.6.19 on 2026-12-03, commit 57d90c8). 26 skills, 5 persona agents, 10 commands, 7 shared checklists, three-tier evals (trigger vocabulary with positive and negative owner prompts, behavioral grading).
Why it matters: the owner called it more structured. Its engineering skills are 5 to 10 times deeper than the Anthology engineering knowledge packs (code-review-checklist, documentation, deploy-checklist, testing-strategy), and it fills the security, threat-model and dependency-review gaps.
Fit: attaching it whole is a poor default. It duplicates anthology-superpowers (TDD, debugging, planning, a second meta-router named using-agent-skills), adds five tool-unrestricted agents, and tells agents to use Chrome DevTools MCP, host npx, Lighthouse, axe and pa11y, brew and git worktree add, all against Anthology rules. Its plugin wires no hooks and no MCP; hooks in its hooks folder are opt-in.
Recommended path: vendor selected skills into plugins/anthology/knowledge with the LICENSE and a rewrite of rule-breaking lines, first security-and-hardening, code-review-and-quality, performance-optimization, documentation-and-adrs; adopt its section skeleton and trigger-eval format. Full report: .superpowers/sdd/2026-12-04-agent-skills-eval.md
