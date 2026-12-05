---
name: 'skill-packs smoke and the files a new smoke touches'
description: 'How the skill-packs smoke runs, and the pins a new smoke or cli-syntax.sh change moves'
metadata:
  type: project
  modified: 2026-12-05
---

The skill-packs smoke (crates/anthology-dev/src/smoke/cases/skill_packs.rs) needs claude and the anthology binary but no model: it adds the runtime fixture marketplace to a scratch config folder, runs the seeded binary with CLAUDE_BIN set to the claude under test, and attaches, lists, confirms and detaches the fixture packs. Adding a smoke moves four pins: the SMOKES length and the names test in smoke/mod.rs, the names list and the len assert in crates/anthology-dev/tests/smoke.rs, and the exact exec line of ci/jobs/cli-syntax.sh pinned in crates/repo-tests/tests/cutover_ci.rs. Why: each failed on the first full repo-tests run. The atl_rename test fails on the Zorin host only because git there cannot list tracked files; it is not caused by a change. Lint on Zorin prints rustfmt diffs one stage at a time, so apply them by hand and rerun.
