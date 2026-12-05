---
name: 'Helper tests on macOS: folder names with old in them, and slow perl in the fake tool'
description: 'Why two claude_engine tests passed on Linux and failed on macOS CI, and how the fake now avoids it'
metadata:
  type: project
  modified: 2026-12-06
---

On macOS the tempdir is under /var/folders, so any text check that looks for a short word (old, led, ers) in settings or logs that name test paths can hit the folder name. Use a marker word no path holds. Also: starting perl takes tens of milliseconds on macOS, so a fake that backgrounds `perl -e setpgrp...` and writes `$!` at once hands the test a pid that has not left the worker group yet; crates/anthology-helper/tests/data/fake-claude.sh MODE:tool now writes sleep.pid from inside perl after setpgrp. Why: PR 447 macOS shard failed on these two tests only. The macOS job is a host Mac in some sessions: ps -A -o pid=,ppid=,pgid=,sess= works there (sess prints 0), so groups_below in crates/anthology-helper/src/pgid.rs needs no change. A gitleaks finding in a commit that sits in several stacked branches was cleared with a narrow allowlist entry in .gitleaks.toml (rule, file, exact text) because a rewrite needs a force push of each branch.
