---
name: 'scripts/rust-test.sh run cargo fmt applies formatting in the worktree'
description: 'run mode mounts the worktree writable, so cargo fmt -p <crate> rewrites files; no lint-diff copying needed'
metadata:
  type: reference
  modified: 2026-12-06
---

With Docker, scripts/rust-test.sh run cargo fmt -p anthology-helper rewrites the files in the mounted worktree. Why: lint mode only prints diffs, so applying fmt in run mode saves hand-formatting. Check afterwards with run sh -c "cargo fmt -p <crate> --check && cargo clippy -p <crate> --all-targets --locked -- -D warnings" (about 3 s warm).
