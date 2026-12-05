---
name: 'gh pr checks --watch exits 1 right after update-branch'
description: 'After gh pr update-branch the watch can fail at once with no checks reported; find the queued ci run by headSha and watch it by run id'
metadata:
  type: project
  modified: 2026-12-06
---

After gh pr update-branch, gh pr checks N --watch exited 1 at once with "no checks reported on the branch" because the new ci run was still queued. Fix: gh run list --branch <head> --limit 3 --json databaseId,status,headSha to get the queued run id for the new head, then watch it with timeout 170 gh run watch <id> --exit-status || echo still running. Why: the run is created a few seconds after the push; a watch started before it exists fails at once and looks like a red result.
