---
name: 'Board skill and docs name the GitHub labels exactly'
description: 'plugins/anthology/skills/board/SKILL.md and docs/board.md list the GitHub label names of the lead plan; keep them in step with the plan'
metadata:
  type: project
  modified: 2026-12-06
---

The board skill (plugins/anthology/skills/board/SKILL.md) and docs/board.md name the GitHub Issues labels exactly: needs:, state:, release: and prio: groups. They mirror the lead plan in .superpowers/plans/2026-12-06-github-tracking.md, which lives in the main checkout and is not tracked. When a label is renamed, change both files and the plan together. Both files say the anthology board github command is planned and not available yet; remove that line only when the command ships. Since 2026-12-06 no first-party doc names the old task tracker (owner decision); only CHANGELOG history and agent notes keep the name, and those are not edited.
