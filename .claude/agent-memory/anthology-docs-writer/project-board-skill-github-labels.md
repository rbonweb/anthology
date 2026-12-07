---
name: 'Board skill and docs name the GitHub labels exactly'
description: 'plugins/anthology/skills/board/SKILL.md and docs/board.md list the GitHub label names, in the no-space form (needs:owner-decision, state:in-progress); keep them in step with the lead plan'
metadata:
  type: project
  modified: 2026-12-07
---

The board skill (plugins/anthology/skills/board/SKILL.md) and docs/board.md name the GitHub Issues labels exactly, in the no-space form: needs:, state:, release: and prio: groups (for example needs:owner-decision, state:in-progress). The form has no space after the colon because it is easier to quote in gh commands; the lead plan in .superpowers/plans/2026-12-06-github-tracking.md is the source. When a label is renamed, change both files and the plan together. Both files name the habits (one state label per issue, changed with gh issue edit --remove-label and --add-label; owner assignment on needs:owner-* issues; the AI note and marker on lead comments) and the optional Projects v2 board. The anthology board github preview|apply sentence is stated as shipped, with the --plugin-root flag; if it stops being true, change that sentence. No test pins the label text.
