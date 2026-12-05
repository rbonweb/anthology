---
name: 'Skill packs page mirrors packs.rs'
description: 'docs/skill-packs.md repeats the packs.rs exit codes, limits, runs_code keys and attach checks, so both change together'
metadata:
  type: project
  modified: 2026-12-05
---

docs/skill-packs.md repeats facts from crates/anthology-runtime/src/packs.rs: the exit codes 0, 1, 2 and 3, the confirm note, the size limits (5000 entries, 16 levels deep, 64 MiB of files, a 64 KiB manifest), the runs_code key list, and the attach checks (truncated, verified, and the uninstall after a failed check). The page was written from the skills T5 branch, and no test pins its text to the code, so a change to any of these in packs.rs needs the same change in the page and a changelog line.

How to apply: before you edit the page, grep packs.rs for the constant or key the sentence names. After a change to exit codes or JSON keys, read the exit-code table and the attach steps again.
