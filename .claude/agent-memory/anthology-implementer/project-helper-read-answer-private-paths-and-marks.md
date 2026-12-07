---
name: 'Helper run: read answer path, private-path rule, mark expiry, on_quota'
description: 'Where a read answer goes, how run.rs refuses private paths, how quota marks expire, where on_quota comes from'
metadata:
  type: project
  modified: 2026-12-06
---

A read job never takes an output path: run.rs finish_read writes <ah>/helper/out/<run_id>.md (folder 700, file 600, create_new) and the result field out names it; the CLI run.rs refuses --out as a usage error. Why: a caller-named path let model text overwrite any file the user owns (settings.json, shell rc).
real_path in crates/anthology-helper/src/run.rs refuses a spec or input whose canonical path holds the components .config then anthology-helper, or whose path or any ancestor has the same (dev, inode) as the key or helper folder. Why: a macOS firmlink spelling canonicalizes to itself, so a starts_with check on the canonical key folder misses it. A firmlink cannot be built in a test, so the component rule is tested with a real folder holding .config/anthology-helper elsewhere, and the inode rule through the is_or_under unit test.
status.rs marks: mark_failed_until stores an optional until (epoch). run_job calls clear_expired(now) before it makes the chain, and only a quota mark that named a reset time carries until. Credit, auth and access marks never expire. When every enabled connection is marked, run ends unavailable naming the ids.
JobResult.on_quota is wait or sonnet for status quota (config.quota, or sonnet when args.urgent) and null for every other status; the key sits after resets_at in the JSON. The CLI usage text lives in USAGE in crates/anthology-cli/src/cmd/helper/run.rs (the crate path anthology-helper/src/cli does not exist).
