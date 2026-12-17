//! `hook()`: the PreToolUse hook entry (GD2): guard.py `main`, failing closed (design §9.5, F-10).
//!
//! - **Envelope** (GC-6): stdin is decoded as lossy UTF-8 and parsed with `pycompat::json`. Not JSON,
//!   not an object, or a `tool_name` that is not a string → allow (exit 0), as guard.py does.
//!   An integer past Python's 4300-digit limit is not malformed JSON but an input too large to
//!   read: guard.py's `ValueError` allowed it; Rust blocks it as too complex (G0; owner
//!   direction, fail closed, D-8).
//! - **Verdict**: a block writes `Blocked by anthology-guardrails ({rule}): {message}\n` and exits 2.
//!   [`Verdict::Incomplete`] writes the GC-14 limit line, [`Verdict::TooComplex`] the `(G0)` line.
//! - **Panics** (m-5): [`hook`] installs a silent panic hook, so nothing but our line reaches stderr, and
//!   runs the check under `catch_unwind`: a panic gives the GC-14 panic line and exit 2.
//! - **Watchdog** (m-R6): [`hook`] starts a thread before it reads stdin. After 8 s (a short time with
//!   the `test-watchdog` feature) it writes the GC-14 limit line and exits the process with 2, unless
//!   the hook has finished first.
//! - **Shim mode** (N2-I1, GC-17): an allow also writes exactly [`ALLOW_TOKEN`] and `\n` to stderr;
//!   everything else is the plain mode's output, byte for byte.
//!
//! Stdout is always empty.

use std::io::{Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anthology_pycompat::json::{self, Value};
use anthology_shell::{Limits, Opaque, PathVars, READ_VALUE_STOP, UNSEEN_VALUE_STOP};

use crate::check::{TOO_COMPLEX, TOO_COMPLEX_EMBEDDED, TOO_COMPLEX_ID, Verdict, check_named};
use crate::path_vars::HostPathVars;

/// The shim's allow token (GC-17), written with one `\n` on an allow in `--shim` mode only.
pub const ALLOW_TOKEN: &str = "anthology-guard:allow:v1";

/// GC-14, guard binary, panic (with its newline).
pub const PANIC_LINE: &str = "Blocked by anthology-guardrails (internal): the guard failed on this input; \
     it was blocked to be safe. Report it, and disable anthology-guardrails with /plugin until a fixed \
     version ships if this keeps happening\n";

/// GC-14, guard binary, limit or watchdog (with its newline).
pub const LIMIT_LINE: &str = "Blocked by anthology-guardrails (internal): the guard could not finish \
     analyzing this input (time or pattern limit); it was blocked to be safe. Rephrase the command; if \
     this keeps happening, disable anthology-guardrails with /plugin\n";

/// [`PANIC_LINE`] for a host that has no `/plugin` command (`embedded`, [`crate::host::embedded`]): no
/// `/plugin` text, and the same block.
pub const PANIC_LINE_EMBEDDED: &str = "Blocked by anthology-guardrails (internal): the guard failed on this input; \
     it was blocked to be safe. Report it if this keeps happening\n";

/// [`LIMIT_LINE`] for a host that has no `/plugin` command (`embedded`, [`crate::host::embedded`]): no
/// `/plugin` text, and the same block.
pub const LIMIT_LINE_EMBEDDED: &str = "Blocked by anthology-guardrails (internal): the guard could not finish \
     analyzing this input (time or pattern limit); it was blocked to be safe. Rephrase the command\n";

/// The hook's watchdog (GC-13: 8 s; the `test-watchdog` feature makes it short so a test can see it).
pub const WATCHDOG: Duration = if cfg!(feature = "test-watchdog") {
    Duration::from_secs(2)
} else {
    Duration::from_secs(8)
};

/// With the `panic-on-marker` feature, a hook input holding this text panics inside the check (m-5).
#[cfg(feature = "panic-on-marker")]
pub const PANIC_MARKER: &str = "anthology-guard-test-panic-marker";

/// What the hook decided: the exit code and the exact stderr (stdout is always empty).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HookResult {
    pub code: i32,
    pub stderr: String,
}

impl HookResult {
    fn allow(shim: bool) -> HookResult {
        HookResult {
            code: 0,
            stderr: if shim {
                format!("{ALLOW_TOKEN}\n")
            } else {
                String::new()
            },
        }
    }

    fn block(stderr: String) -> HookResult {
        HookResult { code: 2, stderr }
    }
}

/// The block line for a verdict, or `None` for an allow.
pub fn block_line(verdict: Verdict) -> Option<String> {
    block_line_for(verdict, false)
}

/// [`block_line`] for a host that may have no `/plugin` command (`embedded`, [`crate::host::embedded`]):
/// the `(G0)` line then has no `/plugin disable` parenthetical, and the limit line ([`LIMIT_LINE_EMBEDDED`])
/// has no `/plugin` text. Every other line is the same.
pub fn block_line_for(verdict: Verdict, embedded: bool) -> Option<String> {
    match verdict {
        Verdict::Allow => None,
        Verdict::Block(rule) => Some(format!(
            "Blocked by anthology-guardrails ({}): {}\n",
            rule.id(),
            rule.message()
        )),
        Verdict::Incomplete => Some(limit_line(embedded).to_string()),
        Verdict::TooComplex => {
            let message = if embedded {
                TOO_COMPLEX_EMBEDDED
            } else {
                TOO_COMPLEX
            };
            Some(format!(
                "Blocked by anthology-guardrails ({TOO_COMPLEX_ID}): {message}\n"
            ))
        }
    }
}

/// The GC-14 limit line for a host: [`LIMIT_LINE_EMBEDDED`] when `embedded`, else [`LIMIT_LINE`].
fn limit_line(embedded: bool) -> &'static str {
    if embedded {
        LIMIT_LINE_EMBEDDED
    } else {
        LIMIT_LINE
    }
}

/// The GC-14 panic line for a host: [`PANIC_LINE_EMBEDDED`] when `embedded`, else [`PANIC_LINE`].
fn panic_line(embedded: bool) -> &'static str {
    if embedded {
        PANIC_LINE_EMBEDDED
    } else {
        PANIC_LINE
    }
}

/// The hook for one raw input, without the process-wide parts (the panic hook, the watchdog): the
/// envelope, the check under `catch_unwind`, the output. The difftest and the fuzz target call this.
pub fn decide(raw: &[u8], home: &str, shim: bool) -> HookResult {
    decide_with(raw, home, shim, &Limits::default())
}

/// [`decide`] with explicit limits (a test forces a backtrack limit, GC-19).
pub fn decide_with(raw: &[u8], home: &str, shim: bool, limits: &Limits) -> HookResult {
    decide_for(raw, home, shim, limits, false)
}

/// [`decide_with`] for a host: `embedded` ([`crate::host::embedded`]) drops the `/plugin disable`
/// parenthetical from the `(G0)` line and the `/plugin` text from the limit and panic lines. The verdict,
/// the exit code and the rule are the same either way.
pub fn decide_for(
    raw: &[u8],
    home: &str,
    shim: bool,
    limits: &Limits,
    embedded: bool,
) -> HookResult {
    decide_with_vars(raw, home, shim, limits, embedded, None)
}

/// [`decide_for`] with the host path variables the user vouches for ([`crate::path_vars`]); `None` is
/// [`decide_for`].
pub fn decide_with_vars(
    raw: &[u8],
    home: &str,
    shim: bool,
    limits: &Limits,
    embedded: bool,
    vars: Option<&dyn PathVars>,
) -> HookResult {
    let verdict = catch_unwind(AssertUnwindSafe(|| {
        let data = match json::loads_bytes_lossy(raw) {
            Ok(data) => data,
            // `ValueError`: a number past the integer-digit limit
            Err(e) if e.type_name() == "ValueError" => {
                return (Verdict::TooComplex, String::new());
            }
            Err(_) => return (Verdict::Allow, String::new()),
        };
        let Some(map) = data.as_object() else {
            return (Verdict::Allow, String::new());
        };
        let Some(tool_name @ Value::Str(_)) = map.get("tool_name") else {
            return (Verdict::Allow, String::new());
        };
        #[cfg(feature = "panic-on-marker")]
        if String::from_utf8_lossy(raw).contains(PANIC_MARKER) {
            panic!("panic-on-marker");
        }
        let null = Value::Null;
        let tool_input = map.get("tool_input").unwrap_or(&null);
        let (verdict, cause, stop, fragment) =
            check_named(tool_name, tool_input, home, limits, vars);
        let command = tool_input
            .as_object()
            .and_then(|o| o.get("command"))
            .and_then(Value::as_str)
            .filter(|_| verdict == Verdict::TooComplex);
        (
            verdict,
            hints_for(command, cause, stop.as_deref(), fragment.as_deref()),
        )
    }));
    match verdict {
        Ok((v, hints)) => match block_line_for(v, embedded) {
            None => HookResult::allow(shim),
            Some(line) if !hints.is_empty() => {
                HookResult::block(format!("{}{hints}\n", line.trim_end()))
            }
            Some(line) => HookResult::block(line),
        },
        Err(_) => HookResult::block(panic_line(embedded).to_string()),
    }
}

/// The hints for a `(G0)` line: what the text of `command` shows (a double-quoted script with an
/// expansion, a lone backtick) and what anthology-shell marked (`cause`, [`crate::check_explained`]). Each hint
/// comes at most once, however many ways it was found. `stop` (anthology-shell's `Analysis.named_stop`) is
/// the construct the analysis stopped at, named first ([`stop_hint`]); the subscript hint is then left out,
/// since its advice (keep the text to a data program's argument) is already followed. Hints only: they
/// change no verdict.
fn hints_for(
    command: Option<&str>,
    cause: Option<Opaque>,
    stop: Option<&str>,
    fragment: Option<&str>,
) -> String {
    let mut hints: Vec<&str> = Vec::new();
    let mut add = |hint: &'static str| {
        if !hints.contains(&hint) {
            hints.push(hint);
        }
    };
    if command.is_some_and(quoted_script_expansion) {
        add(QUOTED_SCRIPT_HINT);
    }
    if command.is_some_and(lone_backtick_in_double_quotes) {
        add(LONE_BACKTICK_HINT);
    }
    let glob_paren = command.is_some_and(unquoted_glob_paren);
    if glob_paren {
        add(GLOB_PAREN_HINT);
    }
    if stop.is_none() && command.is_some_and(subscript_substitution) {
        add(SUBSCRIPT_HINT);
        if command.is_some_and(bracket_test_substitution) {
            add(TEST_BRACKET_HINT);
        }
    }
    // audit 2 (L): a `(` after `time` that stayed too complex: say why, not "the program comes from a variable"
    let time = command.is_some_and(time_paren);
    if time {
        add(TIME_HINT);
    }
    // a `case` arm that starts with a glob (`*)`) is read as a program that is a glob
    let case_arm = command.is_some_and(case_arm_glob);
    if case_arm {
        add(CASE_ARM_HINT);
    }
    match cause {
        // the cause is another one, named above: a `(` after `time`, a glob group, a `case` arm
        Some(Opaque::DynamicCommandWord) if time || glob_paren || case_arm => {}
        Some(Opaque::DynamicCommandWord) => add(PROGRAM_HINT),
        Some(Opaque::Eval | Opaque::ShellScriptFromExpansion) => add(QUOTED_SCRIPT_HINT),
        Some(Opaque::Source) if command.is_some_and(writes_then_runs) => add(WRITTEN_SCRIPT_HINT),
        Some(Opaque::Source) => add(SOURCE_HINT),
        Some(Opaque::StdinShellUnreadable) => add(STDIN_SHELL_HINT),
        _ => {}
    }
    let hints = match stop {
        Some(stop) => format!("{}{}", stop_hint(stop), hints.concat()),
        None => hints.concat(),
    };
    // Audit `g0-fragment`: name the exact source fragment/segment when anthology-shell identified one.
    // The base TOO_COMPLEX text (the copyable "write the script to a file" rewrite) stays untouched.
    match fragment {
        Some(fragment) => format!("{hints}{}", fragment_hint(fragment)),
        None => hints,
    }
}

/// Audit `g0-fragment`: the hint putting the exact offending fragment on the `(G0)` line. The fragment is
/// the text as written in the command, so the reader can find and split or literalise that one part.
/// Text only: it changes no verdict and carries no directive.
fn fragment_hint(fragment: &str) -> String {
    format!(". The offending fragment is `{fragment}`")
}

/// Audit C (review I2): the hint naming the construct the analysis stopped at (`stop`, "the command `unset`",
/// "the assignment to `RANDOM`").
pub fn stop_hint(stop: &str) -> String {
    if stop == UNSEEN_VALUE_STOP {
        return format!(". Stopped at {stop}{UNSEEN_VALUE_HINT}");
    }
    if stop == READ_VALUE_STOP {
        return format!(". Stopped at {stop}{READ_VALUE_HINT}");
    }
    format!(
        ". Stopped at {stop}: it can carry text from a command's arguments or output into a place the \
         shell evaluates, where a `[...]` subscript runs a command. Run it in its own call, or give it a \
         literal value"
    )
}

/// Session audit: what follows [`READ_VALUE_STOP`] on the `(G0)` line. A line the command reads is a value the
/// guard cannot see, and an argument shaped like a subscript (a regex such as `\w[\w-]*` in a `perl` or `echo`
/// argument) is one the shell may evaluate, so the two cannot share a call.
pub const READ_VALUE_HINT: &str = ": put the `read` loop and the text with brackets in different calls, \
     or give the bracket text to grep, rg, jq or aws (their arguments are never read as names), or put \
     the script in a file and run the file";

/// Audit C re-review 3: what follows [`UNSEEN_VALUE_STOP`] on the `(G0)` line, a rewrite that keeps the
/// value out of the place the shell evaluates.
pub const UNSEEN_VALUE_HINT: &str = ": a command's output or a file name such as `a[$(cmd)]` runs `cmd` \
     there. Rewrite it: get the value in one call, then do the arithmetic or test in a separate step or \
     another tool, or write the value as a literal (`echo $(( 42 * 2 ))`)";

/// Added to the `(G0)` line when the program (or a command) is only known at run time: it comes from a
/// variable, a glob, or another command's output (`xargs`, a substitution).
pub const PROGRAM_HINT: &str = ". The program comes from a variable, a glob or another command's \
     output: write its path literally";

/// Added to the `(G0)` line when a shell reads a script that the guard cannot see (a heredoc, a pipe).
pub const STDIN_SHELL_HINT: &str = ". A shell that reads its script from a heredoc or pipe cannot be \
     checked: run the commands directly, one per call";

/// Added to the `(G0)` line when a command runs a file the guard cannot read (`source`, `. file`, or a
/// shell given a script file).
pub const SOURCE_HINT: &str =
    ". A sourced file or script cannot be read: run its commands directly";

/// Carve-out (c): added to the `(G0)` line when the command holds a double-quoted script with an expansion
/// in it, which the outer shell fills in before the script runs, so the guard cannot read it.
pub const QUOTED_SCRIPT_HINT: &str = ". A `$` inside a double-quoted script (`sh -c \"...\"`, `eval \
     \"...\"`, `trap \"...\"`) is filled in before the guard can read the script: put the script in single \
     quotes and pass values as arguments (`sh -c '... \"$1\" ...' _ \"$x\"`)";

/// Carve-out (c): `command` holds, outside quotes, `-c "`, `eval "` or `trap "` whose double-quoted text holds
/// an unescaped `$` followed by a name, a digit, `{`, `(`, `@` or `*`. A hint only: it changes no verdict.
fn quoted_script_expansion(command: &str) -> bool {
    const OPENERS: [&[u8]; 3] = [b"-c \"", b"eval \"", b"trap \""];
    let b = command.as_bytes();
    // the index after the double-quoted text starting at `from`, and whether it holds an expansion
    let quoted = |from: usize| {
        let mut j = from;
        let mut expands = false;
        while j < b.len() && b[j] != b'"' {
            if b[j] == b'\\' {
                j += 2;
                continue;
            }
            expands |= b[j] == b'$'
                && b.get(j + 1).is_some_and(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'{' | b'(' | b'@' | b'*')
                });
            j += 1;
        }
        (j + 1, expands)
    };
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'\'' => {
                k = (k + 1..b.len())
                    .find(|&j| b[j] == b'\'')
                    .map_or(b.len(), |j| j + 1);
            }
            b'"' => k = quoted(k + 1).0,
            _ => match OPENERS.iter().find(|o| b[k..].starts_with(o)) {
                Some(opener) => {
                    let (end, expands) = quoted(k + opener.len());
                    if expands {
                        return true;
                    }
                    k = end;
                }
                None => k += 1,
            },
        }
    }
    false
}

/// Added to the `(G0)` line when a double-quoted word holds a backtick that is not closed (a grep
/// pattern in double quotes that ends in a backtick): the backtick starts a command substitution, so
/// the guard cannot read the word.
pub const LONE_BACKTICK_HINT: &str =
    ". A backtick inside double quotes runs a command; put the pattern in single quotes";

/// `command` holds a double-quoted text with an odd number of backticks that a backslash does not
/// escape, so one of them is unmatched. A hint only: it changes no verdict, and a command that is
/// too complex for another reason may get it when the text is odd (an accepted false hint).
fn lone_backtick_in_double_quotes(command: &str) -> bool {
    let b = command.as_bytes();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'\'' => {
                k = (k + 1..b.len())
                    .find(|&j| b[j] == b'\'')
                    .map_or(b.len(), |j| j + 1);
            }
            b'"' => {
                let mut ticks = 0;
                k += 1;
                while k < b.len() && b[k] != b'"' {
                    match b[k] {
                        b'\\' => k += 1,
                        b'`' => ticks += 1,
                        _ => {}
                    }
                    k += 1;
                }
                if ticks % 2 == 1 {
                    return true;
                }
                k += 1;
            }
            _ => k += 1,
        }
    }
    false
}

/// Audit C: added to the `(G0)` line when a `(` stands unquoted inside a word (`src/routes/(site)/x`) or
/// among a command's words (`find / ( -path a -o -path b )`): zsh reads it as a glob group or glob
/// qualifiers, which can run code, and bash as a syntax error.
pub const GLOB_PAREN_HINT: &str = ". An unquoted `(` inside or among a command's words is a zsh glob \
     group or qualifier: quote the word (`'src/(site)/x'`) or escape the parentheses (`\\(` and `\\)` for \
     find)";

/// Audit C: added to the `(G0)` line when a `[` has a backtick or `$(` after it before its `]`: the shell
/// may read it as an array subscript, which runs the command inside.
pub const SUBSCRIPT_HINT: &str = ". A `[` with a backtick or `$(` before its `]` can be an array \
     subscript, which runs that command: run the command first in its own call, or keep such text to a \
     single-quoted argument of grep, rg, jq or aws";

/// Session audit: added after [`SUBSCRIPT_HINT`] when the `[` is a test written `[ ARGS ]` around a
/// substitution, most often the wait loop of a quoted script (`bash -c 'until [ "$(cmd)" -ge 3 ]; do ...'`).
/// `test ARGS` is the same test with no bracket, and the guard reads it plainly.
pub const TEST_BRACKET_HINT: &str = ". For a test, write `test ARGS` in place of `[ ARGS ]`: \
     `until test \"$(cmd)\" -ge 3; do sleep 5; done` has no bracket to read as a subscript";

/// `command` holds a test written `[ ... ]` (a `[` followed by a blank, at the start of a word or a quoted
/// script) with a `$(` or a backtick before its ` ]`. A hint only: it changes no verdict.
fn bracket_test_substitution(command: &str) -> bool {
    let b = command.as_bytes();
    command.match_indices("[ ").any(|(k, _)| {
        let word_start = k == 0
            || matches!(
                b[k - 1],
                b' ' | b'\t' | b'\n' | b'\'' | b'"' | b';' | b'&' | b'|' | b'('
            );
        let tail = &command[k + 2..];
        let end = tail.find(" ]").unwrap_or(0);
        word_start && end > 0 && (tail[..end].contains("$(") || tail[..end].contains('`'))
    })
}

/// Session audit: added to the `(G0)` line when a `case` arm after the first starts with a glob or a
/// variable (`;; *)`, `;; *x*)`, `;; $v)`). The analysis does not read a `case`: an arm after `;;` is a word
/// at the start of a command, so a glob there is a program that is a glob.
pub const CASE_ARM_HINT: &str = ". A `case` arm after `;;` that starts with a glob or a variable \
     (`*)`, `*x*)`) is read as a command to run, not as a pattern: write the arms as `if [ \"$x\" = a ]; \
     then ...; elif ...; fi`, or put the script in a file and run the file in a separate command";

/// `command` holds, outside quotes, a `;;` whose next word starts with `*`, `?`, `[` or `$`. A hint only.
fn case_arm_glob(command: &str) -> bool {
    let b = command.as_bytes();
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'\'' => {
                k = (k + 1..b.len())
                    .find(|&j| b[j] == b'\'')
                    .map_or(b.len(), |j| j + 1);
            }
            b'"' => {
                k += 1;
                while k < b.len() && b[k] != b'"' {
                    k += if b[k] == b'\\' { 2 } else { 1 };
                }
                k += 1;
            }
            b';' if b.get(k + 1) == Some(&b';') => {
                let next = b[k + 2..]
                    .iter()
                    .find(|c| !matches!(c, b' ' | b'\t' | b'\n' | b'\r'));
                if next.is_some_and(|c| matches!(c, b'*' | b'?' | b'[' | b'$')) {
                    return true;
                }
                k += 2;
            }
            _ => k += 1,
        }
    }
    false
}

/// Session audit: added in place of [`SOURCE_HINT`] when the command writes a file and then runs it (`cat >
/// f.sh <<'EOF' ... EOF` then `bash f.sh`): the guard reads a script from the call it is in, not from a
/// file written in the same call.
pub const WRITTEN_SCRIPT_HINT: &str = ". The command writes a file and then runs it: write the \
     file in one call (the Write tool), then run it alone in the next call";

/// `command` redirects output to a name (`> f`, `>> f`, `tee f`) that a later word of the command repeats
/// (`bash f`, `. f`, `node f`). A hint only, given where the cause is already a script the guard cannot
/// read.
fn writes_then_runs(command: &str) -> bool {
    let words: Vec<&str> = command.split_whitespace().collect();
    words.iter().enumerate().any(|(k, w)| {
        let target = match *w {
            ">" | ">>" | "tee" => words.get(k + 1).copied(),
            _ => w
                .strip_prefix(">>")
                .or_else(|| w.strip_prefix('>'))
                .filter(|t| !t.is_empty() && !t.starts_with('&')),
        };
        target.is_some_and(|t| {
            let t = t.trim_matches(['\'', '"', ';', '&', '|']);
            !t.is_empty()
                && words
                    .iter()
                    .skip(k + 2)
                    .any(|other| other.trim_matches(['\'', '"', ';', '&', '|']) == t)
        })
    })
}

/// `command` holds, outside quotes and not after a backslash, a `(` that is not the start of `$(`, `<(`,
/// `>(`, `=(` or `((`, not an empty `()`, and that either follows a `/` (a path component in parentheses,
/// `src/routes/(site)`), or follows a blank after a word and comes before a `-` or `!` (find's grouping,
/// `find / ( -path a -o -path b )`). Code in a heredoc or a quoted script (`print(1)`) does not count. A
/// hint only: it changes no verdict.
fn unquoted_glob_paren(command: &str) -> bool {
    let b = command.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'/' | b'-');
    let blank = |c: &u8| matches!(c, b' ' | b'\t');
    let mut k = 0;
    while k < b.len() {
        match b[k] {
            b'\\' => k += 2,
            b'\'' => {
                k = (k + 1..b.len())
                    .find(|&j| b[j] == b'\'')
                    .map_or(b.len(), |j| j + 1);
            }
            b'"' => {
                k += 1;
                while k < b.len() && b[k] != b'"' {
                    k += if b[k] == b'\\' { 2 } else { 1 };
                }
                k += 1;
            }
            b'(' => {
                let next = b.get(k + 1).copied();
                let before = b[..k].last().copied();
                let opener = matches!(before, Some(b'$' | b'<' | b'>' | b'=' | b'('))
                    || matches!(next, Some(b')' | b'('));
                let in_path = before == Some(b'/');
                let among = before.as_ref().is_some_and(blank)
                    && b[..k]
                        .iter()
                        .rev()
                        .find(|c| !blank(c))
                        .is_some_and(|&c| word(c))
                    && b[k + 1..]
                        .iter()
                        .find(|c| !blank(c))
                        .is_some_and(|c| matches!(c, b'-' | b'!'));
                if !opener && (in_path || among) {
                    return true;
                }
                k += 1;
            }
            _ => k += 1,
        }
    }
    false
}

/// Audit 2 (L): added to the `(G0)` line when a `(` follows the word `time` (quoted or not) and the command is
/// still too complex. Only a plain `time` alone before the `(` is a subshell; every other spelling lets zsh read
/// the `(...)` as a glob group among the program's arguments.
pub const TIME_HINT: &str = ". A `(` after `time` is a subshell only when `time` is written plain, is the \
     first word of its command and the `(` follows it directly (`time (cmd)`); `'time' (...)`, `A=1 time \
     (...)` and `time -p (...)` make it a zsh glob group, and so does any `disable` or alias in the command. \
     Write `time (cmd)` on its own, or run `cmd` without `time`";

/// `command` holds the word `time`, with or without quotes around it, then blanks, then a `(`. A hint only.
fn time_paren(command: &str) -> bool {
    let b = command.as_bytes();
    command.match_indices("time").any(|(k, _)| {
        let word = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'/');
        let before = k.checked_sub(1).map(|j| b[j]);
        // after the word: closing quotes, blanks, an optional `-p`, blanks, then the `(`
        let skip = |mut at: usize, set: &[u8]| {
            while b.get(at).is_some_and(|c| set.contains(c)) {
                at += 1;
            }
            at
        };
        let mut at = skip(skip(k + 4, b"'\""), b" \t");
        if b[at..].starts_with(b"-p") {
            at = skip(at + 2, b" \t");
        }
        !before.as_ref().is_some_and(word) && b.get(at) == Some(&b'(')
    })
}

/// `command` holds a `[` followed, before the next `]`, by a backtick or `$(`. A text scan of the whole
/// command, quotes included (a subscript is evaluated after quote removal). A hint only.
fn subscript_substitution(command: &str) -> bool {
    // every `[` between two `]` reaches the same `]`, and the first one's text holds the others': one pass
    command.split(']').any(|piece| {
        piece
            .split_once('[')
            .is_some_and(|(_, inner)| inner.contains('`') || inner.contains("$("))
    })
}

/// Shared between the hook and its watchdog: set once the hook's result is final.
struct Done {
    finished: Mutex<bool>,
    wake: Condvar,
}

/// Starts the watchdog: after `limit`, unless `done` is set, it writes the limit line (the one for a host
/// when `embedded`) and exits 2. It holds the lock while it exits, so a hook finishing at the same moment
/// cannot write a second line.
fn start_watchdog(done: Arc<Done>, limit: Duration, embedded: bool) {
    // The deadline counts from the call, not from when the thread first runs.
    let deadline = Instant::now() + limit;
    let spawned = std::thread::Builder::new()
        .name("anthology-guard-watchdog".into())
        .spawn(move || {
            let Ok(mut finished) = done.finished.lock() else {
                return;
            };
            while !*finished {
                let now = Instant::now();
                if now >= deadline {
                    let mut err = std::io::stderr().lock();
                    let _ = err.write_all(limit_line(embedded).as_bytes());
                    let _ = err.flush();
                    std::process::exit(2);
                }
                finished = match done.wake.wait_timeout(finished, deadline - now) {
                    Ok((guard, _)) => guard,
                    Err(_) => return,
                };
            }
        });
    // A thread that cannot start leaves no watchdog; the check itself is bounded (anthology-shell's work
    // budget and the backtrack limit), so the hook still finishes.
    drop(spawned);
}

/// The PreToolUse hook (plan §3.5): the watchdog first, then stdin, then the check.
pub fn hook(stdin: &mut dyn Read, home: &str, shim: bool) -> HookResult {
    hook_with(stdin, home, shim, &Limits::default(), WATCHDOG)
}

/// [`hook`] with explicit limits and watchdog time (tests).
pub fn hook_with(
    stdin: &mut dyn Read,
    home: &str,
    shim: bool,
    limits: &Limits,
    watchdog: Duration,
) -> HookResult {
    run_hook(
        stdin,
        || (home.to_string(), None),
        shim,
        false,
        limits,
        watchdog,
    )
}

/// [`hook`] for the CLI: `setup` gives the home folder and the host path variables
/// ([`HostPathVars::new`]), and runs after the watchdog has started, so a slow passwd lookup (HOME
/// unset) and the file system checks of the variables are under the watchdog too. `embedded` is
/// [`crate::host::embedded`].
pub fn hook_resolving(
    stdin: &mut dyn Read,
    setup: impl FnOnce() -> (String, Option<HostPathVars>),
    shim: bool,
    embedded: bool,
) -> HookResult {
    run_hook(stdin, setup, shim, embedded, &Limits::default(), WATCHDOG)
}

fn run_hook(
    stdin: &mut dyn Read,
    setup: impl FnOnce() -> (String, Option<HostPathVars>),
    shim: bool,
    embedded: bool,
    limits: &Limits,
    watchdog: Duration,
) -> HookResult {
    let done = Arc::new(Done {
        finished: Mutex::new(false),
        wake: Condvar::new(),
    });
    start_watchdog(Arc::clone(&done), watchdog, embedded);
    std::panic::set_hook(Box::new(|_| {}));
    let (home, vars) = setup();
    let vars = vars.as_ref().map(|v| v as &dyn PathVars);
    let mut raw = Vec::new();
    let result = match stdin.read_to_end(&mut raw) {
        Ok(_) => decide_with_vars(&raw, &home, shim, limits, embedded, vars),
        // Python's read raising meant "allow"; Rust cannot see the call, so it blocks (fail closed).
        Err(_) => HookResult::block(panic_line(embedded).to_string()),
    };
    if let Ok(mut finished) = done.finished.lock() {
        *finished = true;
        done.wake.notify_all();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: &str = "/home/tester";

    fn payload(tool: &str, input: &str) -> Vec<u8> {
        format!("{{\"tool_name\": \"{tool}\", \"tool_input\": {input}}}").into_bytes()
    }

    #[test]
    fn allow_and_block_in_both_modes() {
        let allow = payload("Bash", r#"{"command": "git status"}"#);
        assert_eq!(
            decide(&allow, HOME, false),
            HookResult {
                code: 0,
                stderr: String::new()
            }
        );
        assert_eq!(
            decide(&allow, HOME, true),
            HookResult {
                code: 0,
                stderr: "anthology-guard:allow:v1\n".into()
            }
        );
        let block = payload("Bash", r#"{"command": "npx playwright install"}"#);
        let plain = decide(&block, HOME, false);
        assert_eq!(plain.code, 2);
        assert_eq!(
            plain.stderr,
            "Blocked by anthology-guardrails (G1): run it inside Docker (OrbStack); for browser work \
             use BrowserOS Neo\n"
        );
        assert_eq!(decide(&block, HOME, true), plain);
    }

    #[test]
    fn malformed_envelopes_allow() {
        for raw in [
            &b"not json"[..],
            b"",
            b"[]",
            b"{\"tool_name\": 5}",
            b"\xff\xfe",
        ] {
            assert_eq!(decide(raw, HOME, false).code, 0);
            assert_eq!(decide(raw, HOME, true).stderr, "anthology-guard:allow:v1\n");
        }
    }

    #[test]
    fn an_integer_past_the_digit_limit_blocks_as_too_complex() {
        let too_complex = block_line(Verdict::TooComplex).unwrap();
        for digits in [4301, 100_000] {
            let raw = payload(
                "Bash",
                &format!(r#"{{"command": "ls", "n": {}}}"#, "9".repeat(digits)),
            );
            for shim in [false, true] {
                assert_eq!(
                    decide(&raw, HOME, shim),
                    HookResult {
                        code: 2,
                        stderr: too_complex.clone()
                    }
                );
            }
        }
        // at the limit, and as a float, it is an ordinary number
        let raw = payload(
            "Bash",
            &format!(r#"{{"command": "ls", "n": {}}}"#, "9".repeat(4300)),
        );
        assert_eq!(decide(&raw, HOME, false).code, 0);
        let raw = payload(
            "Bash",
            &format!(r#"{{"command": "ls", "n": {}.5}}"#, "9".repeat(5000)),
        );
        assert_eq!(decide(&raw, HOME, false).code, 0);
        assert!(too_complex.contains("/plugin disable anthology-guardrails@anthology"));
    }

    #[test]
    fn a_forced_regex_limit_gives_the_limit_line() {
        let raw = payload("Bash", r#"{"command": "cat $HOME/x"}"#);
        let low = Limits { backtrack_limit: 0 };
        let r = decide_with(&raw, HOME, true, &low);
        assert_eq!(
            r,
            HookResult {
                code: 2,
                stderr: LIMIT_LINE.into()
            }
        );
    }

    #[test]
    fn the_lines_are_gc_14_byte_for_byte() {
        let tail = "; if this keeps happening, disable anthology-guardrails with /plugin";
        assert_eq!(
            LIMIT_LINE,
            format!(
                "Blocked by anthology-guardrails (internal): the guard could not finish analyzing \
                 this input (time or pattern limit); it was blocked to be safe. Rephrase the \
                 command{tail}\n"
            )
        );
        assert_eq!(
            PANIC_LINE,
            "Blocked by anthology-guardrails (internal): the guard failed on this input; it was \
             blocked to be safe. Report it, and disable anthology-guardrails with /plugin until a \
             fixed version ships if this keeps happening\n"
        );
        assert_eq!(ALLOW_TOKEN, "anthology-guard:allow:v1");
    }

    #[test]
    fn a_hint_comes_once_and_only_for_a_named_cause() {
        let quoted = r#"sh -c "echo $x""#;
        for cause in [Opaque::Eval, Opaque::ShellScriptFromExpansion] {
            // the text and the cause both call for it: one copy; the cause alone: one copy
            assert_eq!(
                hints_for(Some(quoted), Some(cause), None, None),
                QUOTED_SCRIPT_HINT
            );
            assert_eq!(
                hints_for(Some("bash x"), Some(cause), None, None),
                QUOTED_SCRIPT_HINT
            );
        }
        assert_eq!(
            hints_for(Some(quoted), None, None, None),
            QUOTED_SCRIPT_HINT
        );
        assert_eq!(
            hints_for(Some(quoted), Some(Opaque::DynamicCommandWord), None, None),
            format!("{QUOTED_SCRIPT_HINT}{PROGRAM_HINT}")
        );
        assert_eq!(
            hints_for(None, Some(Opaque::Source), None, None),
            SOURCE_HINT
        );
        assert_eq!(
            hints_for(None, Some(Opaque::StdinShellUnreadable), None, None),
            STDIN_SHELL_HINT
        );
        // a named stop comes first and replaces the subscript hint
        let data = "grep 'a[`x`]' f; unset x";
        assert_eq!(hints_for(Some(data), None, None, None), SUBSCRIPT_HINT);
        assert_eq!(
            hints_for(Some(data), None, Some("the command `unset`"), None),
            stop_hint("the command `unset`")
        );
        assert!(stop_hint("the command `unset`").starts_with(". Stopped at the command `unset`:"));
        // an unseen value gets the rewrite advice in place of the generic tail
        assert_eq!(
            stop_hint(UNSEEN_VALUE_STOP),
            format!(". Stopped at {UNSEEN_VALUE_STOP}{UNSEEN_VALUE_HINT}")
        );
        // the other reasons name nothing, and no command and no cause names nothing
        for cause in [
            Opaque::DepthCap,
            Opaque::InterpreterCode,
            Opaque::UnknownWrapperOption,
            Opaque::Unbalanced,
            Opaque::RegexLimit,
        ] {
            assert_eq!(hints_for(Some("ls"), Some(cause), None, None), "");
        }
        assert_eq!(hints_for(None, None, None, None), "");
    }

    #[test]
    fn the_lines_are_gc_14() {
        assert!(
            LIMIT_LINE.ends_with(
                "; if this keeps happening, disable anthology-guardrails with /plugin\n"
            )
        );
        assert_eq!(LIMIT_LINE.matches('\n').count(), 1);
        assert_eq!(PANIC_LINE.matches('\n').count(), 1);
        assert!(PANIC_LINE.contains("(internal): the guard failed on this input; it was blocked"));
        let too = block_line(Verdict::TooComplex).unwrap();
        assert!(
            too.starts_with("Blocked by anthology-guardrails (G0): this command is too complex")
        );
    }
}
