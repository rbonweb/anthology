---
name: 'Releasing from a worktree: push HEAD to build yourself; plugin update skips a same-version plugin'
description: 'release.sh --push pushes HEAD to a same-named remote branch, and claude plugin update will not refresh an installed version whose plugin.json did not change'
metadata:
  type: project
  modified: 2026-12-06
---

In a worktree on a branch not named build, scripts/release.sh --push runs git push --atomic origin HEAD tag, which creates a remote branch with the worktree branch name instead of updating build. Run release.sh without --push, then git push --atomic origin HEAD:refs/heads/build refs/tags/<tag> after checking git merge-base --is-ancestor origin/build HEAD. Why: build is checked out in the main checkout, so the worktree cannot use that branch name. Second fact: claude plugin update compares plugin.json versions only. If plugin.json already said 0.6.6 when the owner installed it, the later release tag of 0.6.6 (new lock, new bin pin) is reported as already at the latest version and the installed cache keeps the old anthology.lock. Check the cache copy of anthology.lock after an update, and bump the plugin version before a release when the owner has the pre-release build installed. Workspace version bump: cargo update --workspace --offline in the rust container fixes Cargo.lock; fuzz/Cargo.lock needs cargo update --workspace without --offline (libfuzzer-sys is not in the offline cache).
