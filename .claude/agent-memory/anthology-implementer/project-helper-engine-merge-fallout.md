---
name: 'Helper engine merge: where the task branches clash'
description: 'gate.rs holds two tasks, the CLI fake docker needs kill state, stream fixtures skip the spelling test'
metadata:
  type: project
  modified: 2026-12-06
---

crates/anthology-helper/src/gate.rs holds config_ready (session start) and gate/gate_lazy (helper run) in one file; two task branches each made it alone, so merge by keeping both. The CLI test fake docker (crates/anthology-cli/tests/data/helper/fake-docker.sh) must list no container after docker kill, because the runner lists a second time and fails closed when one is still named. Recorded stream fixtures under crates/anthology-helper/tests/data/stream/ carry a skill text with a UK spelling, so that folder is in the EXCLUDED list of crates/repo-tests/tests/us_english.rs. Why: these three broke the first full run of the merged branch.
