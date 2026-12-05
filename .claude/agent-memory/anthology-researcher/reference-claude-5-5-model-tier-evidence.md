---
name: 'Claude 5.5 tier evidence (2026-12-05)'
description: 'List prices, benchmark gaps, Haiku cliff and subagent evidence for choosing haiku, sonnet or opus per subagent task'
metadata:
  type: reference
  modified: 2026-12-05
---

List prices per MTok (platform pricing page, read 2026-12-05): Haiku 5.5 in 0.10, 5m write 0.125, read 0.01, out 0.50 up to 100K prompt, all five times higher above 100K. Sonnet 5.5 2 / 2.50 / 0.10 / 10. Opus 5.5 4 / 5 / 0.20 / 20. Fable 5.2 8 / 10 / 0.20 / 40. All 1M context, 128K output. Terminal-Bench 4.0: Haiku 39.2, Sonnet 70.6, Opus 66.4 (xhigh). Anthropic internal test: Haiku subagents under Opus 5.5 medium cut cost 32 percent and pass rate about 4 points, no better than lowering effort; on defect search Haiku subagents scored 0.677 F1 against 0.831 with Sonnet subagents. Opus lead with Sonnet subagents cost about a third less than Opus alone at same score. Why it matters: our Sonnet implementer agents average about 208K cached context per turn, so Haiku runs there sit above the 100K price cliff and the per-turn advantage falls from about 19x to about 2.6x. Cost per 1M output tokens including cache traffic at list price, using the 2026-12-01 audit ratios: Sonnet about 45, Opus agent about 102, Haiku about 2.2 (under the cliff). Prices and benchmarks move each release: recheck the pricing page before reuse.
