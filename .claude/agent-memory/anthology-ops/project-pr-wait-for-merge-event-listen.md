---
name: 'Waiting for a PR to merge: watch exits at once after checks end'
description: 'gh pr checks --watch returns at once once all checks are done, so a wait loop on a merge needs gh event listen'
metadata:
  type: project
  modified: 2026-12-06
---

After all checks on a PR finish, gh pr checks N --watch exits at once, even when the PR is still OPEN. A loop built on it spins without waiting. To wait for a merge, use timeout 170 gh event listen --resource https://github.com/<owner>/<repo>/pull/N --event com.github.pull_request.state.changed.v1 --timeout 160s, then read gh pr view N --json state -q .state. The stream can drop with no data for 45s and reconnect; the wait still ends at the timeout. Why: a 90-minute wait for another agent merge ran about 88 minutes this way, with the PR still OPEN and one red build job from a known timing flake.
