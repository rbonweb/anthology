---
name: 'Release chain 0.2.23 notes'
description: 'Download race with attestation verify, lock PR shape, release.sh pair from detached origin/build'
metadata:
  type: project
  modified: 2026-12-07
---

Chain ran clean on the second round: PRs 487 and 485, bump PR 489, tag anthology-bin--v0.2.23 (run 47782668897), lock PR 490, release.sh anthology 0.6.11 then anthology-guardrails 0.2.29 from detached origin/build with one atomic push, sync PR 491. (1) gh release download --clobber can move to the background after 180 s and keep rewriting the archives; running gh attestation verify before it exits gives HTTP 404 because the hashes are of partial files. Check shasum against checksums.txt first (shasum -c needs the files in cwd, so compare by hand). With full files all four archives verified, x86_64-linux-musl included. (2) The lock PR needs a guardrails changelog fragment (11-pin-bin-X.md, Fix: line); plugin.json versions were already at the release versions from the author PRs. (3) release.sh for both plugins ran back to back in the same worktree, each about 4 minutes, output file stays empty until exit so read it with tail -f in 170 s chunks; a sh until loop on the output file is blocked by the G0 guard. (4) After merging the sync PR, mergeStateStatus stayed UNSTABLE while the build push CI run still had macOS shards pending; wait for that run too, then CLEAN. Why: saves the false 404 alarm and a wasted wait.
