---
name: 'remote-build with KEEP_REMOTE can reuse a stale build: touch edited files'
description: 'A source edited while an earlier run waited for a slot has an older mtime than that run build, so cargo skips the rebuild'
metadata:
  type: feedback
  modified: 2026-12-04
---

With ANTHOLOGY_KEEP_REMOTE=1 the next run rsyncs only changed files and cargo compares mtimes. If you edit a file while an earlier queued run is still waiting for a slot, that run copies the old tree and builds after your edit time; the edited file then looks older than the build and the next run does not recompile that crate (anthology-shell stayed at the old code; the symptom was tests passing or failing as if the edit were absent). Why: cost an hour of wrong conclusions in guard audit 2 task L. How to apply: touch every edited source file before each run, and check the Compiling lines of the output for the crate you changed.
