---
name: model-tiers-haiku-by-default-for-clear-spec-work-sonnet-for-judgment-opus-only-for-large-open-planning
description: "Owner 2026-12-05: Haiku is the default for any clear-spec task; Sonnet for design judgment, integration, security, hard bugs; Opus or Sonnet for planning and research"
metadata:
  node_type: memory
  type: feedback
  modified: 2026-12-05T13:44:52.521Z
  originSessionId: 1c9fb279-a45d-4d27-8e78-1ddd82c1e344
---

Owner rules (2026-12-04, raised 2026-12-05 after measuring 79% Sonnet / 16% Haiku agents since the 0.6.4 install):
- Opus: the lead (orchestrator, thinking) only. Research, architecture, planning agents run on Sonnet; Opus for an agent only when the lead passes it for a large, open design.
- Pick the agent by the job, not the user's word (owner 2026-12-05): "research" often means look. Find files, read code, check a fact or version, fetch a known page: scout (Haiku). Analysis, audits, measurement, comparing options across sources: researcher (Sonnet). Bugs: debugger. Data: 43 researcher runs Dec 2-5, 19 on Opus, 18 with no web use at all.
- Sonnet: feature work that needs design judgment, multi-module integration, security-sensitive code, every security review, hard debugging. Choose it for a stated reason.
- (Superseded 2026-12-05 by the evidence lines below: implementation and first reviews stay on Sonnet.) Earlier rule: Haiku as the default for clear-spec tasks.
- Escalation: a Haiku agent that fails the same task twice, or blocks for lack of capability, re-runs on Sonnet; record it.
Why: the owner wants Haiku to do a step above trivial work; Sonnet carried ~80% of agent tokens, mostly implementer tasks from detailed plans.
How to apply: pass the model per task when dispatching; plans label each task's Model by these rules; never pass an agent's own default just because it is the default.
- Evidence (model-fit audit 2026-12-05, `.superpowers/sdd/2026-12-05-model-fit/report.md`, 5 days, ~1000 dispatches): the lead is 66% of Opus spend and 37% of its cost was mechanical (CI polling, merge pre-checks, merges, probes); Opus reviews match Sonnet's critical rate at 4x cost; Haiku plan-implementation took 1.3-2x turns and 57% of its messages crossed the 100K price cliff; a 5-file Haiku fix round regressed.
- Lead: hand CI watching, merge pre-checks, merges, pushes and probes to `ops`/`scout` (Haiku); keep only decisions, briefs, answers.
- Implementation (plan tasks and prose): Sonnet. Haiku only as a measured pilot for small schema/proto tasks. Fix rounds: own model; fresh Haiku only for 1-2 files and at most 2 findings.
- Haiku: lookups, fetch a known page, docs without design judgment, ops, scoped re-reviews of non-security diffs under 4 files. Keep Haiku prompts under 100K.
- Opus agents: whole-phase design and the final review of large or security-critical branches only.
- Lead model (owner 2026-12-05): sessions start on Sonnet with Opus as advisor (`model: sonnet`, `advisorModel: opus`); `/model opus` for big planning sessions. Anthology setup offers the same as a confirmed diff. Re-measure the lead after 1-2 days with the model-fit scripts.
