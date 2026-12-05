---
name: 'Helper tests: fake docker once, secret fixtures, remote lint order'
description: 'Traps in anthology-helper container and commit tests'
metadata:
  type: project
  modified: 2026-12-05
---

Write the fake docker script once (OnceLock) before any test spawns a program: a script still open for writing while another test thread forks fails with ETXTBSY. Drive pass, fail, silent and noisy runs by env vars passed in the Env, not by writing more scripts.
A secret fixture on a line like token = <value> also matches credential-assignment, so assert on a line like see <value> when only the token label is wanted.
scripts/remote-build.sh test stops at the first failing test binary (commit before container before worktree, alphabetical), and lint stops at the first fmt diff before clippy runs: fix fmt from the diff in the log and run lint again.
Why: found building the helper worktree, container and commit tasks. No host rustfmt exists, so fmt diffs are applied by hand from the lint log.
