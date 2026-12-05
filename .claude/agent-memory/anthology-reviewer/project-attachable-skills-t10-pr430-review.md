---
name: 'Attachable skills task 10 (PR 430) review findings'
description: 'Head 7c7fa31e: docs match packs.rs, setup.rs, project_rules.rs; gaps are digest wording for remote sources, unreadable dependencies, merge order after T6'
metadata:
  type: project
  modified: 2026-12-05
---

Head 7c7fa31e (docs only): runs_code list, exit codes, limits (5000 entries, 16 levels, 64 MiB, 64 KiB manifest, 180 s, 10 matches), verify and uninstall text, rules cap 7, 256 byte entries, 256 KiB files, 40 char job label all match code on build. README 94 of 120 lines. Open: (1) digest paragraph says every file in the pack folder with no line that a source claude fetches itself has no files in the digest and verified is false; (2) dependency section says inspect each dependency but not that one may be unreadable and a yes then covers it unread (T6 skill says so); (3) page documents /anthology:skills while T6 (PR 427) is unmerged, so merge after 427; (4) exit table says attach uninstalled it though the uninstall can fail; (5) CONTRIBUTING.md line 40 still says four user commands. Why: check these in a later round. Method: git show of packs.rs from origin/build into the tool-results file, then Read with offsets.
