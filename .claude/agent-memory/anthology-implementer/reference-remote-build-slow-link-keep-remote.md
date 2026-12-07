---
name: 'Slow link to the build host: run checks one after another with KEEP_REMOTE'
description: 'Seven parallel remote-build runs each rsynced the full tree and stalled; one run with ANTHOLOGY_KEEP_REMOTE=1 and later runs incremental'
metadata:
  type: reference
  modified: 2026-12-05
---

Why: on 2026-12-05 hulk took about 10 minutes (about 100 KB/s) for the first 86 MB rsync, and seven parallel runs each did their own full sync and stalled for 14 minutes with an idle host.
Fix: write a throwaway script in the worktree that runs the checks one after another with ANTHOLOGY_KEEP_REMOTE=1, so only the first run pays the full sync. Delete it before committing, then run --clean-ours (it also removes the kept folder).
Caveat: with KEEP_REMOTE, touch files you edit between runs (see the debugger note on stale mtimes). A clean merge checkout with no edits needs nothing.
Check progress with du on the remote folder over ssh; the logs stay empty until a run ends.
