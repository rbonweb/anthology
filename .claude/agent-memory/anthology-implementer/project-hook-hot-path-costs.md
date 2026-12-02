---
name: 'Hook hot path: what each fork costs and the rules that keep it fast'
description: 'Per-call costs on macOS, the platform stamp, single lib.sh load with an EXIT trap, and the fork-free fast paths in atl-hook and no-attribution'
metadata:
  type: project
  modified: 2026-12-02
---

Measured 2026-12-02 on an arm64 Mac (/bin/sh is bash 3.2): sh start 3.4 ms, each grep/sed/tr/uname/wc exec about 2 ms, a lib.sh parse about 1.6 ms, the bin/anthology shim about 20 ms over the binary. The Bash chain costs its slowest hook (hooks run in parallel), which is bin/atl-hook on a rewrite.
Rules now in place: atl-hook sets ATL_PERM_CLASSIFY to the installed binary (same lookup as installedAnthology in hooks/mods/util.ts) and decides its rulings with case where no grep can match; tests in crates/anthology-runtime/tests/atl_install.rs stub grep/sed/tr/head on PATH and fail if one starts. Hooks load lib.sh once with command . under an EXIT trap: command . returns non-zero on a syntax error in dash, BusyBox and bash, and the trap catches an exit inside lib.sh. lib.sh anth_platform_hot reads <ah>/bin/.target (written by anth_bootstrap via anth_target_save) instead of two uname runs; the uname-stub tests still pass because only the bootstrap writes the stamp. Keep wc -c in anth_lock: it is the NUL-byte check the invalid-lock tests pin.
Why: performance.md (audit 2026-12-02) found about 100 ms per Bash call; these cut the chain to about 34 ms. Bench recipe: run each hook as /bin/sh script with the payload from a file (not a pipe written in turn, or the chain looks serial), 30 runs, median and p95.
