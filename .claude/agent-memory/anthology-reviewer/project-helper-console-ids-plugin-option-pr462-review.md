---
name: 'Helper Console ids plugin option (PR 462) review findings'
description: 'Head 30f31424: add-on rule holds, manifest validates; gaps are blocking config lock at session start, misleading note suffix, stale marks'
metadata:
  type: project
  modified: 2026-12-06
---

Review of PR 462 at 30f31424. Held: no settings.json or .claude.json read or write in src; userConfig shape passes claude plugin validate --strict (2.1.332); unset option leaves config and empties plugin-ids.json; kept ids keep label and enabled; sync idempotent. Gaps: config::lock is a blocking flock with no O_NOFOLLOW/O_NONBLOCK (store.rs update_json has them), and setup apply --check holds that lock across 30 s HTTP calls, so session start can block until the 60 s hook timeout. HELPER_IDS_FIX suffix is added to every sync error, not only bad ids. Config save then write_ids then status::clear is not atomic; a failure leaves stale marks. A running job can re-mark a dropped id. Docs say Configure options but Claude Code docs say Configure and /plugin configure. Why it matters: same lock and note patterns will recur for any hook-side sync into helper files.
