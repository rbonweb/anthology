---
name: 'Helper engine task 22 (helper connections) review findings'
description: 'Head 701bd1d2: spec holds, CHANGES; check marks transient Down that the runner never clears, key-leak test is vacuous, debug-only override holds'
metadata:
  type: project
  modified: 2026-12-06
---

Round 1 at 701bd1d2 (base 776c7ee2), crates/anthology-cli/src/cmd/helper/connections.rs. Facts: run.rs candidates() skips every connection with a failed mark, and only connections.rs ever calls status::clear, so a check that marks Down (offline, timeout, 5xx) locks the connection out of runs until a later check passes; the runner itself marks only credit, auth, access, quota. The test override is a cfg(debug_assertions) const and fn; release is cargo build --release with no debug-assertions override in Cargo.toml, .cargo or workflows, so the string is absent from the release binary; no CI grep proves it. The key-leak assertion in check_marks_and_clears is vacuous because the fake server never echoes the key. Config load-modify-save has no lock (state files do). Why: later tasks (setup T24, run wiring) reuse the marks and the config save path.
