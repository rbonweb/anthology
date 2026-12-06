---
name: 'Bin version bump must regenerate Cargo.lock with cargo, not sed'
description: 'Hand-editing anthology-* version lines in Cargo.lock missed difftest and repo-tests; the deny job then failed on cargo metadata --locked'
metadata:
  type: project
  modified: 2026-12-06
---

Bump 0.2.18 (d0813563) was done by sed on lock entries named anthology-*. Cargo.lock also pins difftest and repo-tests at the workspace version, and sed missed them, so the release deny job (cargo metadata --locked in the rust image) failed on run 47606561031; build and publish were skipped. Fix that worked: set [workspace.package] version, then run cargo update --workspace --offline at the root and cargo update --manifest-path fuzz/Cargo.toml --workspace --offline for fuzz, both through scripts/rust-test.sh run; then cargo metadata --locked passes in both. Release for 0.2.19 (run 47607994874) then passed on all jobs. Why: the lock holds every workspace member by name, not only the anthology-* prefix. Also: scripts/dev.sh passes paths into the container, so use repo-relative paths (target/...), not host absolute paths.
