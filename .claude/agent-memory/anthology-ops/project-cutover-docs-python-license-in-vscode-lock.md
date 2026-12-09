---
name: 'cutover_docs flags Python-2.0 license in the VS Code extension lock'
description: 'extensions/vscode-inbox/package-lock.json license Python-2.0 fails after_the_cutover_python_is_mentioned_only_where_allowed on Linux and macOS'
metadata:
  type: project
  modified: 2026-12-07
---

PR 480 head 39d317fc: after_the_cutover_python_is_mentioned_only_where_allowed (crates/repo-tests/tests/cutover_docs.rs:201) fails on rust-test-linux shards and rust-test-macos shards with extensions/vscode-inbox/package-lock.json:869 "license": "Python-2.0" flagged. The lock file license string is what trips the python-mention scan, not prose. Why: the scan reads every tracked file body, so a dependency license name in a lock file counts as a Python mention. Fix belongs in the test allow-list or the lock content, not in the CI rerun.
