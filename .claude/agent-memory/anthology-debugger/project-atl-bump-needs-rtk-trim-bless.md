---
name: 'An atl/ change needs a dev.rtk-trim re-bless, and PR CI may not catch it'
description: 'Why build went red after PR 396 and how to bless on Zorin and bring the golden back'
metadata:
  type: project
  modified: 2026-12-02
---

Any atl/ source or atl/Cargo.toml change moves the dev.rtk-trim golden (crates/anthology-dev/tests/golden/dev.rtk-trim.jsonl.gz). On PR 396 the PR CI run did not replay that surface, so the PR was green and build went red on golden_replay::dev_rtk_trim after merge (fixed in PR 400).
Why: the PR scope can skip the golden shard, so a green PR is no proof here.
How to apply: re-bless in the same PR as the atl change. Write a temporary script that runs umask 022, then cargo run --locked --quiet -p anthology-dev -- golden bless --surface dev.rtk-trim, then cargo test --locked -p difftest golden_replay::dev_rtk_trim, then prints the golden as base64 between marker lines. Run it with ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh run sh script.sh, stdout to a file in the worktree. Decode the marker section with base64 -d into the golden path and check it with gzip -t. Remove the scripts and output files before committing.
