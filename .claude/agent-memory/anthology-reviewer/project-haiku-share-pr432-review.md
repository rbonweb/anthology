---
name: 'Haiku share (PR 432) review findings'
description: 'Head 2d5bec04 (round 3) re-review: CHANGES, one low fix. Guide cap 5400 matches guide 5389 and its single pin; budget 26424 arithmetic holds; routing guide now matches the other copies'
metadata:
  type: project
  modified: 2026-12-05
---

Round 3, scope fdc95cf9..2d5bec04. Round 3 is the single commit 2d5bec04 on top of build merge 89397b9b; it touches 8 files. The other commits in the range are build commits, none in the PR files.
Verdict CHANGES, one small fix: codex-tools.md:28-30 states the 1-2 file fresh-Haiku exception without the rounds 1-3 limit, which contradicts fix-loop.md:31 (rounds 4-5 always escalate, even for 1-2 files). Same unqualified wording in docs/agents.md:20, SDD SKILL.md:166 and large-builds 197; the qualifier lives only in fix-loop. Fix: add rounds 1-3 to the exception in codex-tools and the other copies, or accept fix-loop as the owner and say so.
Finding status after round 3: 1 routing guide, resolved (guide 40-42 and 44 match the copies; roster needles and session_start pins updated). 2 roster lowercase needles, partly: job phrase and first trigger clause are pinned exact, but could not verify and the design decision clause are loose substrings. 3 budget comment, resolved: writing-plans 10385 at 86a24b3c (the commit that set architect 25134) and 11680 now, +1295; architect role line read Opus architect then and has no Opus now, -5; 25134 + 1295 - 5 = 26424. 4 codex-tools stale copy, fixed but unqualified (above). 5 fix-loop ambiguity, fixed at fix-loop.md:31.
Guide cap: crates/anthology-runtime/tests/session_start.rs:3038 asserts chars count at most 5400; guide is 5389 characters and 5389 bytes (ASCII). No other pin of the cap.
Open, lead-owned, not in the PR: .claude/memory/feedback-model-tiers.md still says Opus for planning only.
Checks: rustfmt 1.11 passes on roster.rs and session_start.rs at 2d5bec04 (throwaway rust container, stdin, no mount). Patch hunks for codex-tools (25,7 to 25,9) and fix-loop (20,7 to 24,14) match the vendored post-images. vendor check not run; the working tree is not at 2d5bec04.
