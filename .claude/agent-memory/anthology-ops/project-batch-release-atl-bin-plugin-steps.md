---
name: 'Batch release: atl, bin, plugin steps that worked'
description: 'atl.lock has no dev.sh command (write by hand from checksums.txt); run scripts by absolute path in a detached worktree'
metadata:
  type: project
  modified: 2026-12-06
---

atl release 1.3.0-anthology.1 (run 47618884361), bin 0.2.20 (run 47620311021) and plugin 0.6.8 all passed first try. atl.lock has no anthology-dev command: CONTRIBUTING says write version, tag and four sha256 from checksums.txt by hand, then check with scripts/rust-test.sh test -p repo-tests atl_lock. Verify one asset with gh attestation verify. Scripts (rust-test.sh, dev.sh, release.sh) derive the root from their own path, so run them by absolute path from the detached worktree; a relative scripts/... call runs against the main checkout instead. lock write for the bin also changes plugins/anthology-guardrails/anthology.lock, so guardrails needs its own release. Why: avoids running tests or lock edits on the wrong checkout.
