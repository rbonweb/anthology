---
name: 'Adding a guard rule: what else moves'
description: 'G7 (helper key folder) is the model for a Rust-only rule; the table test, ALL length and path heuristics that must list it'
metadata:
  type: project
  modified: 2026-12-05
---

A new Rule (G7, helper key folder) needs: Rule enum, ALL length, id and message in crates/anthology-guard/src/rules/mod.rs; the call sites in check.rs; and the verbatim message list in crates/anthology-guard/tests/rule_table.rs (test_messages_cover_g1_to_g6_verbatim iterates Rule::ALL, so it fails until the new row is added). The Python guard has no G7, so goldens and shipped_parity stay unchanged (Rust may be stricter). In paths.rs a new protected sequence must also join the chains in one_component and expand_by_component, or a brace piece under a cwd inside the folder is skipped as one component. Code words are filtered by may_name_*: G3 hint (config, chrom) misses a relative word, so G7 has its own hint. Match with prefix=false so a folder that only shares the name prefix stays readable.
