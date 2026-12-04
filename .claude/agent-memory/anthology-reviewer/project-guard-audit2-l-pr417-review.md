---
name: 'Guard audit 2 L carve-outs (PR 417) review findings'
description: 'Round 1 (2465658e) and round 2 (4ae11096): bash -n proof still open to the fd-variable redirect, zsh double-colon assign and bracket arithmetic assign in writer arguments; time () holds'
metadata:
  type: project
  modified: 2026-12-04
---

Round 1 (head 2465658e, runtime bash 5.2.15 and zsh 5.9): time, psql -F, grep -cE and single-quote jq held; the name-list rebinding check for bash -n was bypassed by a function named bash, the zsh path array and fpath plus autoload.
Round 2 (head 4ae11096): positive proof in runs_written_file (every entry an inert_writer or a syntax_check, no unquoted paren, no file written under a shell name) closes those three and holds against: =printf, noglob/time/! prefixes, assignment-only entries, >| and &>, spaces in the target, a file named -n, groups, if/for, pipes, BASH_ENV/ENV under -n (bash, sh, dash, zsh -n skip startup files, proven), zshenv under zsh -n (skipped). Heredoc and here-string writers are Allow and harmless (a heredoc command substitution is still analyzed and blocked when it holds a blocked command).
Open, base G0 and head Allow, proven at runtime in bash and zsh: inert_writer never looks at the words after the program. (1) Fd-variable redirect: echo x {PATH}> s.sh; bash -n s.sh sets PATH to the fd number (10 in bash, 11 in zsh) so bash is looked up in a dir named 10 or 11 under the cwd. The lexer ends the word {PATH} as a plain argument. (2) zsh only: echo ${PATH::=10} > s.sh assigns unconditionally to any string. (3) bash and zsh: echo $[PATH=10] and echo ${x[PATH=10]} assign by arithmetic; $((PATH=10)) is blocked but these two are not. Needs an executable named bash, sh, dash or zsh in that dir, planted by an earlier call (mkdir, printf > 10/bash, chmod +x all Allow on base and head, a file under a shell name is only checked when a consumer runs it).
time () anonymous function: the head lexer fix blocks the base-Allow spellings (time (), time ( ), backslash-newline, after ; && | > redirect); time ( NL ) and time (backslash NL) are zsh syntax errors; ! time, braces and coproc with the npx playwright payload were already blocked on base.
CI at 4ae11096: only project_own::an_approved_repo_can_turn_the_routing_guide_off_but_the_safety_rules_stay and project_own::the_floor_is_made_of_guide_lines_word_for_word (anthology-runtime session_start tests) fail, on Linux and macOS shards.
Why: a positive proof over entries still trusts the words inside an allowed entry; shell state can change through redirects and expansions without any other entry.
How to apply: when judging a proof that a command is inert, probe state changes that need no extra entry: {var}> redirects, zsh ${v::=x}, bracket arithmetic, and a plant dir named by digits (the runtime harness plants executables in dirs 10, 11 and 12).
