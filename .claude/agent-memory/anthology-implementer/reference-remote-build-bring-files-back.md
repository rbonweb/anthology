---
name: 'Getting generated files back from the build host'
description: 'remote-build syncs one way; print base64 blocks in the run and decode them locally'
metadata:
  type: reference
  modified: 2026-12-22
---

scripts/remote-build.sh copies the worktree to the host and never copies anything back. For lock files, rustfmt output, budget numbers and blessed goldens, run a temporary script (run sh tmp-script.sh) that does the work and prints each changed file as base64 between marker lines, redirect stdout to a log outside the repo, and decode it locally with a short temporary script; delete both before committing. The host checkout has no git metadata, so the repo-tests atl_rename test fails there with git lists the tracked files here; CI covers it. A leftover temporary .py file also trips cutover_docs on the host.
Why: avoids Rust builds on the owner machine while still committing generated files.
