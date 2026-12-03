---
name: 'Audit C guard carve-outs (PR 399, PR 404) review findings'
description: 'PR 404 at 1917358e: C1, R2, C2, I4 rows block; producer rebinding still open via trap, zsh emulate -c and zsh (P) indirect PATH; child shells in python and sed e are a pre-existing gap'
metadata:
  type: project
  modified: 2026-12-03
---

PR 399 let a subscript shape stand in the arguments of aws, jq, grep, rg and gh api; round 1 Critical (underscore and captured output into RANDOM or OPTIND) fixed at 38af68aa. PR 404 counted substitution output and glob names as unseen values (R2) with two exceptions. Q1 digit producers (date +%s, wc -l from one file, seq, nproc, id -u, id -g) count as seen unless producer_rebound fires; at 1917358e it misses a bash DEBUG trap defining a function with a hex-escaped close paren, zsh emulate sh -c doing the same, and zsh indirect PATH assignment through the (P) flag with the double-colon-equals operator. Q2 now classifies programs by basename, which closed the /usr/bin builtin-wrapper regression. Pre-existing: shell strings inside python os.system and sed e are not read for R2, so an unseen value reaches a child shell.
Why: each gate keys on a name or a text shape the same command can produce another way.
How to apply: for later rounds, pre-plant hijack scripts (a two-call scenario), run with sh linked to bash like macOS, and probe trap, emulate, (P) assignments, hash and alias tables, and interpreter system calls.
