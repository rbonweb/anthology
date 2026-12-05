---
name: 'Helper engine task 11 (scope and diff checks) review findings'
description: 'Head 74259a7d: spec holds; gaps are in-scope symlinks and nested repos passing check, ASCII-only case folding, ancestor symlink in text_size'
metadata:
  type: project
  modified: 2026-12-05
---

Review of crates/anthology-helper/src/scope.rs at head 74259a7d (base b1fe8462). Verified with real git: git status --porcelain=v1 -z --untracked-files=all --no-renames lists a new symlink (to a protected folder or an absolute path) as a plain untracked file, and a nested repo as one record with a trailing slash (src/nested/), contents hidden. check() lets both through when the path sits under a scope entry. Brief has no rule for either, so the fix needs a lead ruling (new Violation variant or Err in changes). TimedGit already passes -c core.fsmonitor=false, so status runs no worker command. Case folding is ASCII only; macOS APFS folds Unicode (Kelvin sign, long s), so a look-alike protected name is not matched. text_size uses symlink_metadata on the last component only, so a symlinked ancestor inside an entry is followed; fix is a per-ancestor lstat, no unsafe needed. Why it matters: later tasks (commit step) reuse changes and check as the only gate before an unreviewed commit; they must also pin HEAD, because git status vs HEAD shows nothing if the worker committed itself.
