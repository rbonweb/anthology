---
name: 'Setup key outside setup_ops: where it is wired and what it pins'
description: 'A user settings key setup adds, like crossSessionInbound, goes in cross_session_op, not setup_ops, so the ops version and session start stay put'
metadata:
  type: project
  modified: 2026-12-05
---

Setup writes a user settings.json key that is not an Anthology pin (crossSessionInbound) through settings::cross_session_op in crates/anthology-settings/src/ops.rs. settings_plan in crates/anthology-runtime/src/setup.rs adds that op to the desired list only while the key is absent. Why not setup_ops: setup_ops feeds ops_version, which session start compares; a key that a user may set to anything must not change that version or trigger the settings-changed line at session start.

The key is also in SHOWN_PATHS, so its value shows in the preview diff (it is a setting, not a secret). test_every_setup_op_is_on_a_shown_path only covers setup_ops, so a new key needs its own shown-path test.

Remove reverts it only while it still reads the value setup wrote, through the stored record that reconcile keeps.

A change to the preview diff needs golden bless --surface setup (503 cases re-recorded for this key). The settings surface golden was not affected: it has no case with this key at the top level.
