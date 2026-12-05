---
name: 'Helper local stores: lock design, Tokens home, file shapes'
description: 'store.rs update_json lock, where Tokens lives, JSON shapes of record, spend and connection state, and how the lock test was proved'
metadata:
  type: project
  modified: 2026-12-05
---

crates/anthology-helper/src/store.rs holds update_json (exclusive std File::lock on <path>.lock, read, change, fsx::atomic_write 0o600, STATE dump preset), read_json (no lock; rename makes reads whole) and Tokens (re-exported as record::Tokens). A missing, non-UTF-8, non-JSON or non-object file reads as an empty object, so a damaged store is replaced. Shapes: record.json {"entries":[...]} oldest first, keep 50 per (model, mode), outcome names first_run, after_retry, failed; spend.json {conn:{YYYY-MM:usd}}; connections-state.json {"failed":{id:{"reason","ts"}}}. Why: flock locks belong to the open file description, so threads of one process contend and the parallel test is honest. Proved by mutation: with the lock call removed, parallel_spend_adds_lose_nothing gave 18.0 not 100.0. The month uses anthology_core::clock::utc_date.
