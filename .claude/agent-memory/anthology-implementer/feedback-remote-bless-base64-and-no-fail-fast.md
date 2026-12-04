---
name: 'Zorin bless via base64: skip log lines; no-fail-fast goes before the double dash'
description: 'Decode the golden from the line after the log lines; cargo flags such as --no-fail-fast go before -- in remote-build test'
metadata:
  type: feedback
  modified: 2026-12-04
---

When a golden is blessed on the build host and brought back as base64, the captured output holds log lines (bless and difftest summaries) before the BEGIN marker line and its first base64 line. Start the decode at the line that begins with H4sI, or the decode fails and leaves an empty file (check with gzip -t). In remote-build.sh test, a cargo flag such as --no-fail-fast must come before the double dash; after it libtest rejects it. Without it cargo stops at the first failing test binary, so a run with several packages can hide later failures. Why: cost two reruns in audit 2 task M, each waiting for a free build slot.
