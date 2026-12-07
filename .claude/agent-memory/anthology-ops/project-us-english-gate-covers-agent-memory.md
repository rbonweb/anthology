---
name: 'US English test also scans agent-memory notes'
description: 'rust us_english test scans first-party text including .claude/agent-memory, so a UK spelling in a note fails rust-test-linux'
metadata:
  type: project
  modified: 2026-12-06
---

PR 458 head cf3efc61 failed rust-test-linux shards: first_party_text_has_no_uk_spelling in crates/repo-tests/tests/us_english.rs:561 flagged the double-l UK spelling of canceled at .claude/agent-memory/anthology-implementer/reference-board-skill-kanbanica-edit-files.md:9. Why: the gate reads agent-memory notes as first-party text, so a docs or skill PR goes red on a note alone. Next time: grep the PR notes for UK spellings (the double-l canceled, the "our" forms of behavior and color) before the push; the job log shows the file and line under the panicked line. A note must not spell the UK word out even to warn about it.
