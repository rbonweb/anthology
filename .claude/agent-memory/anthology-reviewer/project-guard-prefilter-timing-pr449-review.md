---
name: 'Guard prefilter timing (PR 449) security review'
description: 'Head 8aedf559: G7 whole-text skip is lossless; cache keyed on full text; only minors'
metadata:
  type: project
  modified: 2026-12-06
---

PR 449 at 8aedf559 (G7 whole-text skip text_may_name_key, scan_code cache): OK on security. The skip only runs on code texts (entry.code, tool code keys); shell words go through words_hit and are untouched. Why it holds: every candidate is a substring of unescape_spaces(text), which only turns backslash-space into a space, and the folder name has no space or backslash, so a name or splice character in a word is in the raw text. Verified by a 400k-case property test (no text-level miss when a word passes may_name_key, incl. Kelvin sign, dotted I, mixed case) and a 6000-case verdict diff against origin/build (identical). Lexical gaps that exist before and after: one-hop reads, d + name concatenation, hex escape in the name, percent-encoded dash, relative anthology-helper/k without .config. Minors: the skip rarely fires on real scripts (almost any script has [ { ? * $ or ~); CodeScan clone copies the texts on every call (use Rc); no timing test where the text names the folder (worst case unmeasured). Ratio bound 10x at 4x size misses growth under n^1.66.
