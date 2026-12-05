---
name: save-claude-plan-limits-helpers-and-no-model-work-first-claude-for-judgment
description: "Owner 2026-12-05: route work so Claude limits go to judgment work; OpenCode Go helper and deterministic commands take the rest, without quality loss"
metadata:
  node_type: memory
  type: feedback
  modified: 2026-12-05T12:55:50.091Z
  originSessionId: 1c9fb279-a45d-4d27-8e78-1ddd82c1e344
---

Owner goal (2026-12-05): the owner is on a Claude plan with usage limits. Extra helpers (OpenCode Go models) exist to keep Claude limits for work that needs Claude, without lowering quality.
- Prefer work that costs no Claude: background shell commands, deterministic Anthology commands, the OpenCode helper.
- The OpenCode helper requires the Go plan at minimum; models by role from Go's list, cheapest capable model by default, hard budget shares for expensive models (they drain the shared Go allowance). Any provider or model the user configures is allowed (owner 2026-12-05); the README says provider choice and its data terms are the user's responsibility.
- Go quota out: wait for the window reset if other work can proceed; Claude (Sonnet) only when blocked or urgent.
- Claude keeps planning, design calls, first and security reviews, and the final check of helper output; tests decide pass/fail; the helper never reviews its own work.
- Measure weekly: Claude tokens by model, helper share, fix rounds as a quality signal.
Why: the owner said "we do not want to use up all our limits in terms of Claude", without compromising quality.
How to apply: when routing any job, ask first whether it needs Claude at all.
- Engine (owner 2026-12-05): the helper is Claude Code itself (headless claude -p) pointed at OpenCode Go per run, never the plan login, so it shares the one Claude setup (MCP, skills, agents, guard). The owner's Anthropic key is never used directly in Claude Code.
- Haiku on the owner's key (owner 2026-12-05, $200/month on that key): the owner attached the key to OpenCode Console (bring-your-own-key) and approved its use from the helper. Haiku-tier work goes to the helper running `claude-haiku-5-5` at `https://opencode.ai/inference/anthropic` with the OpenCode key (billing_source "byok", measured), not the plan's Haiku. No Claude model is ever used through OpenCode Go (owner ruling): every Claude model the helper uses goes through the Console bring-your-own-key address; Go serves only non-Claude models.
- Bring-your-own-key provider ids are settings (owner 2026-12-05): each Console key connection has its own provider id (`console-anthropic`, `console-anthropic-icloud`, and more as keys are added), and models are requested as `<provider id>/<model>`. Unprefixed ids get 403 once several keys exist. Keep an ordered list of connections and fail over on credit or auth errors. Sonnet on the key is the fallback when plan limits run out. Go models stay optional for the cheapest bulk jobs. In-session subagents share the plan login, so until the helper ships, Haiku agents still use the plan.
- Add-on only (owner 2026-12-05): the helper must never change the user's own Claude Code settings, login or provider. Go wiring lives only in the run's own --settings env; never tools like `opencode console setup claude-code` that rewrite the whole config.
- No budgets (owner 2026-12-05): helper runs and nested agents get no spend caps, turn caps or max-budget flags; budgets cause failures mid-work. Provider limits plus failover on credit or auth errors are the only stop.
- Nested agents (owner 2026-12-05): a Sonnet agent should hand literally small work to Haiku itself (nested agent, later the helper) instead of doing it or sending it back to the lead, to go faster and spend fewer tokens.
- Messaging (owner 2026-12-05): sessions may message each other by default, and the lead should be able to message a second-level (nested) agent when Claude Code allows it.
