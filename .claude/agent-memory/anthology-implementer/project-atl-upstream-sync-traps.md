---
name: 'ATL upstream sync (v1.3.0): conflicts, trim table, lock and golden traps'
description: 'What a sync-atl run hits: lock base, trim ops for new upstream tests, getrandom, rtk-trim golden row set'
metadata:
  type: project
  modified: 2026-12-06
---

sync-atl.sh needs a clean tree and a branch base of origin/build: switch --detach first, rename the atl-sync branch after. Merge conflicts are only the fork-trimmed files: take the fork README and installation page, keep both module lists (nix_cmd and opencode_cmd), drop telemetry blocks, keep the fork Cargo.toml version.
atl-trim.sh refuses a lock that cargo would change: base atl/Cargo.lock on the fork lock (git checkout the old commit lock), run cargo metadata without --locked in the pinned image once, then the trim says no changes. Taking upstream lock fails the guard.
New upstream tests that read deleted files (cursor, pi, hermes, openclaw hooks) break atl unit and integration tests: add Sub, Cut or Drop ops to crates/anthology-dev/src/atl_trim/operations.rs, never edit atl/ by hand. A Cut anchor is raw text: use r##"..."## when it holds quote-hash.
Cargo dependency the trim cut as unused can become used (getrandom for invocation ids in 1.3.0): remove the Cut, add it to rtk_claude_only.rs, write an ADR.
dev.rtk-trim golden: changing the op table changes the seed set (ids are kind:path of the first op of each kind per file) and the digested undo-all cases, and bless cannot add rows or re-digest. Recipe: temporary difftest patch that, on bless, rebuilds the cases from surface seeds and generated, keeping old results by id and giving new ids a placeholder exit 99; run bless via scripts/rust-test.sh run sh script; revert the patch; check ids with a diff of the two decompressed files. Keep the op kinds and paths stable when you can to avoid it.
Gate fork tests: a line with an env assignment prefix is never rewritten (plain shape needs atl first), so tests assert parity of lowercase and uppercase and no allow. Repo-tests atl_lock version test stays red until the release writes plugins/anthology/atl.lock.
Why: each of these cost a container round trip in the v1.3.0 sync. How to apply: read this before the next sync-atl run.
