---
name: 'Writing docs that pass the slop corpus'
description: 'How to show specimens and waiver syntax in docs/slop-gate.md, and how the density rules count lists of three in whole files'
metadata:
  type: project
  modified: 2026-12-05
---

Every specimen, rule ID and stock word goes in backticks or a fenced block. Prose outside code is checked by the text and density rules, which slop_corpus runs over README.md, the top-level docs and docs/**. Avoid em dashes, quoted-contrast sentences and stray words such as seamless, even inside a product name, unless they sit in backticks.

Why: the region marker regex in crates/anthology-slop/src/mask/common.rs does not know about code fences, so a whole-line ignore-start marker inside a fenced example opens a real region and shows up as a waiver in slop check. Prefix the example lines with a label so the marker is not at line start.

The page test slop_gate_page_names_every_rule in crates/repo-tests/tests/docs.rs needs each RULES id in backticks; a second test rejects unknown ids.

The density rules read the whole file in the corpus test. A list of three (three words of four or more letters, joined by commas and and or on one line) is allowed at most once per 150 words, so a 978-word README holds six. A new line such as "hooks, servers or code" can push the README over and fail slop_corpus. Use two items, or reword.

How to apply: run the docs suites with --no-fail-fast. Cargo stops at the first failing test binary, and the suites after it never run.
