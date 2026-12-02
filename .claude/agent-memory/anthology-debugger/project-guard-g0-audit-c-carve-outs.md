---
name: 'Guard G0 audit C carve-outs: data programs, brace components, psql output'
description: 'Where the audit C G0 false-alarm fixes live, what each proves, and what stays blocked'
metadata:
  type: project
  modified: 2026-12-02
---

PR 399 (fix/audit-c, workspace 0.2.12) cut G0 false alarms found in the session-audit transcripts.

1. Data programs. crates/anthology-shell/src/collect.rs fail_closed returns Closed (Open, DataWords, Shut). data_program_at gives the program index when the bare program word is aws, jq, grep, egrep, fgrep, rg or gh api, after literal assignments only, with no holder up to it, in a segment with no substitution or arithmetic. A subscript shape (subscript_runs, and nested_subscript_runs in add_one) only after that index sets Ctx.data_words instead of halting. analyze.rs then requires data_words_allowed: every entry and alternate runs a QUIET_PROGRAMS program by bare name (gh only as gh api, export only with literal NAME=value words, an empty program only with assignments), no arith_texts, no "${", no "$name[" (zsh subscript), no function definition text.
Why: the shell evaluates a subscript only in a word it reads as a name or arithmetic itself, never in another program's argument. The gate keeps such words from reaching unset, read, xargs, printf (zsh evaluates %d arguments), sed e, awk system or a shell. Widen it only by adding to the allowlists.

2. Brace cap. crates/anthology-guard/src/paths.rs expand_by_component runs when expand_braces_fully passes 4096 results. It applies only when no brace holds a slash or a backslash; each component is expanded alone, and a value with no protected or home component text and no glob, tilde, dollar, percent, backslash, empty, "." or ".." becomes one stand-in. That is exact for contains_sequence. Many groups inside one component still cap (G0).

3. psql through docker exec. literal_command accepts output redirects (">", ">>", ">&" with a literal target; output_redirect), and shell_args.rs psql_describe accepts one describe command plus one plain name. Input redirects, ">|" and "&>" keep the old reading (the zsh numeric glob c<1-5> problem).

4. Hints in crates/anthology-guard/src/hook.rs: GLOB_PAREN_HINT (an unquoted paren in or among words) and SUBSCRIPT_HINT (a bracket with a backtick or "$(" before its close). Text scans only.

Still blocked on purpose: a script written then run, a program from a variable, unquoted "(site)" paths, python -c or node -e run through docker (read as a shell script), bash -c loops.
Tests: crates/anthology-guard/tests/g0_audit.rs. Some g0_fp.rs shapes moved from TooComplex to Allow with the reason. The golden replay passed without a bless.
repo-tests cutover_docs rejects the word Python in a changelog fragment.
A hint-only change shows as guard.hook golden stderr diffs (the CI replay log lists only the first 10 rows). With no build host, the rows were re-blessed by a Python replica of hints_for that rewrote only the expect.stderr of the rows it changed; the replica first reproduced the CI count of unexplained rows (26) for the earlier scan, and the CI replay then checks it. An early paren scan that fired on any word character put false hints on heredoc code (print(1)); the scan now needs a slash before the paren, or find-style "( -" among words.
