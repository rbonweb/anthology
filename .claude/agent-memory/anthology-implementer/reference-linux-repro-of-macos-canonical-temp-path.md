---
name: 'Reproduce the macOS canonical temp path failure in the Linux container'
description: 'Point TMPDIR at a symlink inside the container so a test that compares a canonical worker folder with a temp path fails on Linux too'
metadata:
  type: reference
  modified: 2026-12-06
---

On macOS the temp folder under var is a link to private var, so a test that compares the canonical folder a worker gets with a tempfile tempdir path fails on macOS CI only. Linux has no such link, so reproduce it in the container: scripts/rust-test.sh run sh -c with mkdir -p of a real folder, ln -sfn of a link to it, then TMPDIR set to the link, then cargo test -p anthology-helper --test run --locked with the test name. Before the canonicalize fix the assertion shows left as the real folder and right as the link. scripts/rust-test.sh test does not pass TMPDIR through (it runs env -i inside the container), so the variable must be set inside the sh -c string. Run the red check before the fix, then the green check after it.
