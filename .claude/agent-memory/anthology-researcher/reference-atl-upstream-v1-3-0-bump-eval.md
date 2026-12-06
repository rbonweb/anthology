---
name: 'atl upstream v1.3.0 bump evaluation (2026-12-06)'
description: 'What rtk v1.2.1 to v1.3.0 changes for the atl fork, what the sync touches, and the verdict'
metadata:
  type: reference
  modified: 2026-12-06
---

Read via gh api compare v1.2.1...v1.3.0 (203 commits, 176 files). Hook protocol and rewrite exit codes (0,1,2,3) for atl hook claude unchanged; shell hook only adds -- to rewrite and a 0.25.0 floor. LICENSE blob identical. Real changes: rusqlite 0.34 to 0.43, toml 0.8 to 1.2, toml_edit 0.22 to 0.25; history.db migration (invocation_id columns, recall_events table); registry.rs env-prefix scanner now rewrites lowercase assignments; permissions.rs line-continuation deny/ask fixes; new nix/terraform/ansible/opentofu filters. Fork-only gate code (atl/src/hooks/anthology_gate.rs, read_only_proof.rs, user_allow.rs) calls permissions:: and registry:: functions, so the merge needs a semantic check, not just textual. Release flow: scripts/sync-atl.sh v1.3.0, set atl/Cargo.toml 1.3.0-anthology.1, tag atl--v..., write plugins/anthology/atl.lock, release plugin. Why saved: the bump decision and its touch points. Upstream had rc builds of 1.3.1 and 1.4.0 on 2026-12-05.
