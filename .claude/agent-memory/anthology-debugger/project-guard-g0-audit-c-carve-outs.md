---
name: 'Guard G0 audit C carve-outs: data programs, integer variables, brace components, psql output'
description: 'What PR 399 lets through G0, the review C1 carriers it must refuse, and why each gate stands'
metadata:
  type: project
  modified: 2026-12-02
---

PR 399 (fix/audit-c, workspace 0.2.12) cut G0 false alarms found in the session-audit transcripts.

1. Data programs. crates/anthology-shell/src/collect.rs fail_closed returns Closed (Open, DataWords, Shut). data_program_at gives the program index when the bare program word is aws, jq, grep, egrep, fgrep, rg or gh api, after literal assignments only, with no holder up to it, in a segment with no substitution or arithmetic. A subscript shape (subscript_runs, and nested_subscript_runs in add_one) only after that index sets Ctx.data_words instead of halting. analyze.rs then asks data_words_blocker, which names the first construct that keeps the command too complex: arithmetic, any substitution (Ctx.substituted, process substitution), "${", "$_", a for or select loop, a function definition, a zsh "$name[" subscript, an assignment written with a quote or backslash (quoted_assignment), a program behind xargs or parallel, an assignment that is not plain_assignment (special_name covers INTEGER_SPECIALS, SHELL_SPECIALS and names starting BASH, ZSH or underscore; the value must be [A-Za-z0-9./:,+@%=-] only), or a program outside QUIET_PROGRAMS.
Why: the security review of PR 399 (C1) showed the word travels: $_ and the bare variable _ hold the last argument, data programs print their arguments into captured output, and an assignment to an integer variable (RANDOM, OPTIND, HISTCMD, SRANDOM) evaluates its value as arithmetic, so "aws s3 ls 'a[$(cmd)]'; RANDOM=$_" and "RANDOM=_" ran cmd in bash. Widen the gate only by adding to the allowlists, never by trusting a carrier.

2. Integer variables anywhere (review I1). add_one marks an assignment (prefix words and the NAME=value args of export, declare, typeset, local, readonly, integer, float) whose value is not digits and signs written in the text. To an INTEGER_SPECIALS name it is unproven at once (Ctx.integer_stop); beside a declares_integer command, any such assignment or a sets_name_from_input builtin (read, mapfile, getopts, printf -v) is unproven (Ctx.nonliteral_assignment). Analysis.named_stop carries the named construct to the guard, check_named returns it, and hook.rs stop_hint puts it first on the G0 line in place of SUBSCRIPT_HINT.

3. Brace cap. crates/anthology-guard/src/paths.rs expand_by_component runs when expand_braces_fully passes 4096 results. It applies only when no brace holds a slash or a backslash; each component is expanded alone, and a value with no protected or home component text and no glob, tilde, dollar, percent, backslash, empty, "." or ".." becomes one stand-in. That is exact for contains_sequence. Many groups inside one component still cap (G0).

4. psql through docker exec. literal_command accepts output redirects (">", ">>", ">&" with a literal target; output_redirect), and shell_args.rs psql_describe accepts one describe command plus one plain name. Input redirects, ">|" and "&>" keep the old reading (the zsh numeric glob c<1-5> problem).

5. Hints in crates/anthology-guard/src/hook.rs: GLOB_PAREN_HINT (an unquoted paren in or among words), SUBSCRIPT_HINT (a bracket with a backtick or "$(" before its close) and stop_hint. Text scans only, linear.

Still blocked on purpose: a script written then run, a program from a variable, unquoted "(site)" paths, python -c or node -e run through docker (read as a shell script), bash -c loops, a quoted assignment beside a data word.
Tests: crates/anthology-guard/tests/g0_audit.rs, including a runtime proof that runs each review bypass in bash 5.1+ (and zsh when present) with stand-in npx, aws and jq. Some g0_fp.rs shapes moved from TooComplex to Allow with the reason.
repo-tests cutover_docs rejects the word Python in a changelog fragment.
A hint-only change shows as guard.hook golden stderr diffs (the CI replay log lists only the first 10 rows). Bless them with difftest on the build host; an early paren scan that fired on any word character put false hints on heredoc code (print(1)); the scan now needs a slash before the paren, or find-style "( -" among words.
