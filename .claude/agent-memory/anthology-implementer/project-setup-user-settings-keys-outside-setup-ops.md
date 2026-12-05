---
name: 'Setup key outside setup_ops: where it is wired and what it pins'
description: 'User settings keys setup adds (crossSessionInbound, model, advisorModel) go through absent_key_op in ops.rs, not setup_ops; a new shown key also moves the settings golden'
metadata:
  type: project
  modified: 2026-12-05
---

Setup writes a user settings.json key that is not an Anthology pin through a settings op in crates/anthology-settings/src/ops.rs: cross_session_op, model_op (sonnet) and advisor_model_op (opus), all built by absent_key_op (None when the key has any value). settings_plan in crates/anthology-runtime/src/setup.rs pushes each op onto the desired list only while its key is absent. Why not setup_ops: setup_ops feeds ops_version, which session start compares; a key a user may set to anything must not change that version or trigger the settings-changed line.

Each key is in SHOWN_PATHS, so its value shows in the preview diff (settings, not secrets). test_every_setup_op_is_on_a_shown_path only covers setup_ops, so each key needs its own shown-path test.

Remove reverts a key only while it still reads the value setup wrote, through the stored record that reconcile keeps.

Goldens: a change to the preview diff needs golden bless --surface setup (503 cases for the three keys). A top-level key in SHOWN_PATHS also changes redaction output, so a key that settings golden cases already hold (model) turns 27 settings cases red until golden bless --surface settings; crossSessionInbound alone did not touch it. Check with golden check --surface setup,settings,hook.session-start on the build host.
