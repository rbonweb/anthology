---
name: 'Board skill and docs name the GitHub labels exactly'
description: 'plugins/anthology/board/github/labels.json is the single list of the 15 GitHub label names; the board skill and docs must match it'
metadata:
  type: project
  modified: 2026-12-07
---

plugins/anthology/board/github/labels.json is the single source for the 15 GitHub label names (needs:, state:, release:, prio: and the chore and request types). The issue templates in plugins/anthology/board/github/ISSUE_TEMPLATE/ and the board skill plugins/anthology/skills/board/SKILL.md and docs/board.md must use the same names. Why: one list keeps the labels the workflows create, the templates apply and the docs describe in step. The lead plan in .superpowers/plans/2026-12-06-github-tracking.md lives in the main checkout and is not tracked; when a label is renamed, change labels.json, the templates and both docs together. Both board docs say the anthology board github command is planned and not available yet; remove that line only when the command ships.
