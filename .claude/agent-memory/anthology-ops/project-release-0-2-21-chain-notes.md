---
name: 'Release chain bin 0.2.21, plugin 0.6.9, guardrails 0.2.27'
description: 'Slow dev.sh calls in a fresh worktree, bin download after install, rebase of the lock commit'
metadata:
  type: project
  modified: 2026-12-07
---

Chain ran clean: bin run 47745514750 passed on all jobs, then lock commit, plugin and guardrails releases. In a fresh detached worktree each scripts/dev.sh call (lock write, lock check) and release.sh takes 3 to 6 minutes because the target volume starts cold and apt runs each time; run them in the background and wait on the task notification, not on pgrep -f (the waiting shell matches its own pattern). gh release download of the four archives took about 3 minutes; keep them under target/rel in the worktree (git-ignored). Build moved with docs-only and VS Code merges while the lock was written, so one git rebase origin/build of the single lock commit was enough. After claude plugin update, the new plugin folder has no bin/anthology until the next session start downloads it; --version exits 127 with "download failed" until then. Why: saves time and avoids a false alarm on the install check.
