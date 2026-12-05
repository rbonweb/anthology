---
name: 'Attachable skills task 4 (PR 429) review findings'
description: 'Round 2 head 38fde18a: I1-I3 closed; open minors are preview cap 8 vs setup cap 7, missing-file claim, untested cap boundary'
metadata:
  type: project
  modified: 2026-12-05
---

Round 1 (8ecbd2bc): --rules written unchecked, preview echoed raw rules, SKILL.md quoting. Round 2 (38fde18a): rules_problem runs in setup::main before apply_full (exit 2, nothing applied, value shown via escape_default, 80 chars, backtick as \u{60}); project_rules::rules_entry_ok = plain_relative (non-empty, <=256 bytes, no odd chars incl U+FFFD, Normal/CurDir only) plus usable() when the path exists, accepts a missing file. Reader change is only plain_relative in usable: entries over 256 bytes, empty, or with U+FFFD now skip; nothing else. Preview counts rules_rejected, rules null = no key, [] = not a list.
Open minors: preview truncates rules at 8 but setup caps --rules at 7 (re-passing 8 listed entries is refused when CLAUDE.md is absent); missing-file entry counts as accepted not rejected though no agent is sent it; rules_entry_ok accepts a path under a symlinked dir that leaves the repo when the leaf is missing (reader skips it later), so the doc claim "never writes an entry the reader would skip" is too strong; ENOTDIR path (CLAUDE.md/x) accepted; the 7-entry boundary and the rules-then-agents partial write are untested; duplicate --rules values not merged.
Method: git diff 8ecbd2bc 38fde18a for the delta; origin/build...head for the PR; CI read once at push time (all non-macOS pending or pass).
