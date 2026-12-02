---
name: 'Guard G0 hints: text scans, cause marks and a named stop'
description: 'Where a G0 message hint is added: hook.rs hints_for, from text scans, the Opaque mark and Analysis.named_stop via check_named'
metadata:
  type: project
  modified: 2026-12-02
---

A hint on the G0 line is built in crates/anthology-guard/src/hook.rs hints_for, only when the verdict is TooComplex, and never changes a verdict. It has three sources. Text scans of the command: a double-quoted script with a dollar (single quotes advised), a lone backtick in double quotes, an unquoted paren in or among words (GLOB_PAREN_HINT) and a bracket with a backtick or "$(" before its close (SUBSCRIPT_HINT). Cause marks: check_named in check.rs (check_explained drops its third value) returns the first anthology-shell Opaque mark on the entries (DynamicCommandWord, then Eval or ShellScriptFromExpansion, then Source, then StdinShellUnreadable), which maps to a program, quoted-script, sourced-file-or-script or heredoc-shell hint. A named stop: Analysis.named_stop, set by anthology-shell when a data word met a carrier (data_words_blocker) or an integer variable got a value that is not digits; stop_hint puts it first ("Stopped at the command `unset`: ...") and SUBSCRIPT_HINT is then left out, since its advice is already followed. Each hint appears once.
Why: the security review of PR 399 (I2) found the subscript hint told the user to do what the command already did; the shell knows the construct, so it names it in Analysis rather than the guard guessing from text.
How to apply: a new hint needs a case in hints_for and a test in crates/anthology-guard/tests/g0_message.rs or g0_audit.rs; a guard.hook golden row may change its message, so run difftest golden check on guard.hook on the build host and bless only the rows that changed, then confirm the rows differ only in G0 stderr.
