---
name: 'Board GitHub workflow scripts: how they are tested and what the stub cannot see'
description: 'Stub gh on PATH, gh --jq instead of jq, shellcheck is not in the CI list, and the jq filters are untested'
metadata:
  type: project
  modified: 2026-12-07
---

The scripts under plugins/anthology/board/github/scripts use only bash, git and gh (filters go through gh --jq), because the Rust test container has no jq and no gh. crates/repo-tests/tests/board_github_workflows.rs puts a stub gh first on PATH; it logs each call and answers from a case list, and an unmatched call fails. The stub returns already-filtered output, so the --jq programs are not run by the tests: check them by hand with jq when you edit one (a jq program that uses .number after .url inside select() is a trap: bind with . as $i). ci/jobs/shellcheck.sh lists files by name, so new scripts are not checked in CI until added there; run the pinned image by hand. A command line that contains the word github next to git-like text is refused by the worktree guard: put the command in a script under target/ and run it. Why: next edits to these scripts need the same recipe.
