---
name: 'lock check-fresh: which includes it can follow'
description: 'check-fresh follows literal includes, OUT_DIR concat and a macro_rules folder concat; any other non-literal include blocks every release'
metadata:
  type: project
  modified: 2026-11-29
---

crates/anthology-dev/src/lock/fresh.rs references() reads includes line by line. It follows a string literal, skips concat!(env!("OUT_DIR"), ...), and (since PR 388) inside a macro_rules! body takes include_str!/include_bytes! of concat!("<folder>/", $var) as a folder reference: every regular file under it, resolved from the source file folder, joins the shipped set. Anything else non-literal is an error that stops scripts/release.sh. Why it matters: a new include shape in a shipped crate (for example the vendored! macro in anthology-scan yara/mod.rs) blocks releases until anthology-dev learns it; fix it in anthology-dev only, because touching a shipped crate makes the pinned binary stale. Run scripts/dev.sh lock check-fresh locally (env -u ANTHOLOGY_BUILD_HOST, after git fetch --tags) to check.
