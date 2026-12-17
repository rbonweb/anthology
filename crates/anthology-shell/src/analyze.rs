//! `analyze()` (SH2): guard_rules.py `_analyze` and `_Entry`. The command is lexed, prefixes are peeled off
//! each segment, and everything that runs (nested shells, substitutions, heredocs fed to a shell, `eval`,
//! `find -exec`, docker shells, atl runners) is flattened into entries in execution order, with the `cd`
//! directory tracked.
//!
//! A heredoc body inside `$(...)` can be read three ways (bash 5, bash 3.2, and any parenthesis ending it;
//! `heredoc::comsub_cut`). When a line where they differ is seen, the command is analyzed again with each other
//! reading, as Python's `_check` does, and the entries of every pass are kept (Python stops at the first pass a
//! rule blocks; the union is what each rule sees across the passes). All passes share one work budget.

use std::collections::BTreeMap;

use crate::collect::{
    Ctx, calls_only_direct, data_words_blocker, evaluates_values, prefixes_allowed,
    sets_positionals, time_demoted, unseen_values, with_path_regexes,
};
use crate::lexer::{Group, GroupId, Reading, Redirect, Work};
use crate::limits::{Limits, extra_limit, work_limit};
use crate::opaque::Opaque;
use crate::path_vars::{PathValue, PathVars, path_vars_allowed};

/// Re-review R2: `Analysis::named_stop` for a substitution's output or a glob's file names used where the
/// shell evaluates values. The guard matches it to give the rewrite advice on its block line.
pub const UNSEEN_VALUE_STOP: &str = "a value the guard cannot see (a command's output or a glob's file \
     names) used where the shell evaluates it (arithmetic, a `[[` comparison or `-v` test, a subscript or \
     `${!...}`)";

/// Session audit: `Analysis::named_stop` for a `read`, `mapfile`, `readarray` or `select` in a command that also
/// holds a word the shell may evaluate as a subscript or an expression (`name[...]`, even in a regex), or
/// arithmetic: the value it reads cannot be seen, so the command is too complex.
pub const READ_VALUE_STOP: &str = "a `read`, `mapfile`, `readarray` or `select` in a command that also \
     holds a word the shell may evaluate (a subscript such as `name[x]`, arithmetic or a `[[` comparison)";

/// A flattened command ready for the per-rule predicates (`_Entry`, field for field, plus `opaque`).
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Entry {
    /// Every word, wrappers included.
    pub raw: Vec<String>,
    pub redirs: Vec<Redirect>,
    /// The program word, lowercased.
    pub prog_path: String,
    /// `prog_name` of the program word.
    pub prog: String,
    pub args: Vec<String>,
    /// The tracked `cd` directory, normalized (`None` until a `cd`).
    pub cwd: Option<String>,
    /// docker: G1 and G2 do not apply.
    pub exempt: bool,
    pub group: GroupId,
    /// Inline code an interpreter runs: its arguments, plus text fed to its stdin.
    pub code: Vec<String>,
    /// What the analysis could not see into (additive; the guard ignores it).
    pub opaque: Vec<Opaque>,
    /// Audit 2 (L): for each word of `raw`, whether it was written only in single quotes, so no expansion
    /// reached it (`Segment::single`). May be shorter than `raw` (a missing entry is `false`). Additive: the
    /// guard rules ignore it; `evaluates_values` reads it.
    pub single: Vec<bool>,
    /// For each word of `raw`, whether no `{`, `}` or `,` stood in it outside quotes and escapes
    /// (`Segment::literal_braces`), so bash brace-expands nothing in it. May be shorter than `raw` (a missing
    /// entry is `false`). Additive: the guard reads it, so a long quoted script (`node -e "..."`) is not read
    /// as a brace expansion too large to check.
    pub literal_braces: Vec<bool>,
}

/// `analyze()`'s result. `groups` holds every group an entry may reference (ids unique, ascending).
/// `incomplete`: the work budget ran out (or a path regex hit its backtrack limit); the guard blocks, "this
/// command is too complex to check safely" (design §9.5).
///
/// `alternates` (fix-wave I, lead ruling Q3=A): other readings of a wrapped command whose option values the
/// tables may have misread (`npx --registry X playwright install` read as `X playwright install`). Each differs
/// from the entry it came from, which is marked `UnknownWrapperOption`. The guard checks them against G1 only.
///
/// `halt_cause`: when the analysis stopped because of a shape that leaves no mark on any entry, the reason it
/// stopped, as the [`Opaque`] that names it (`StdinShellUnreadable`: a shell whose script is another command's
/// output, `curl x | sh` or `sh <<< "$(f)"`; `DynamicCommandWord`: a substitution as the program word). Always
/// `None` for a complete analysis, and for a stop at the work budget or another shape. Additive: nothing else
/// in the result depends on it, and no caller but the guard's message reads it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Hash)]
pub struct Analysis {
    pub entries: Vec<Entry>,
    pub groups: Vec<Group>,
    pub incomplete: bool,
    pub alternates: Vec<Entry>,
    pub halt_cause: Option<Opaque>,
    /// Audit C: the construct that kept the command too complex, named for the guard's block line, when it
    /// is one of two: something that could carry a subscript shape from a data program's arguments to a place
    /// the shell evaluates (`aws s3 ls 'a[...]'; unset x` names "the command `unset`"), or an assignment to
    /// an integer variable from a value that is not digits (`RANDOM=$(cat t)`), or (re-review R2) a
    /// substitution's output or a glob's file names where the shell evaluates values (`x=$(cat t); (( x ))`).
    /// `incomplete` is then set.
    /// Additive, like `halt_cause`.
    pub named_stop: Option<String>,
    /// Audit `g0-fragment`: the exact source word or segment that kept the command too complex, when one
    /// can be named (for example the dynamic program word `$(echo ls)`, the shell in `curl x | sh`, the
    /// whole `unset "a$s"` segment, or an assignment's right-hand side). The guard puts it on the G0
    /// block line while keeping the "write the script to a file" hint. Additive, like `named_stop`:
    /// nothing else in the result depends on it.
    pub stop_fragment: Option<String>,
}

/// `analyze()` with explicit limits (a test lowers `backtrack_limit`).
pub fn analyze_with(command: &str, home: &str, limits: &Limits) -> Analysis {
    analyze_with_vars(command, home, limits, None)
}

/// [`analyze_with`] that reads a `"$NAME"` word of a variable `vars` vouches for as the file it names
/// (carve-out d, [`crate::path_vars`]). When a name was read but the command is not plain
/// (`path_vars_allowed`), or `vars` is `None`, the result is [`analyze_with`]'s as it was before.
pub fn analyze_with_vars(
    command: &str,
    home: &str,
    limits: &Limits,
    vars: Option<&dyn PathVars>,
) -> Analysis {
    let (analysis, used) = run(command, home, limits, vars);
    // nothing read: the analysis is the one without variables (and a second one is not needed)
    if !used.is_empty() && !path_vars_allowed(command, &analysis.entries, &used) {
        return run(command, home, limits, None).0;
    }
    analysis
}

/// One analysis of `command`, and the host variables it read (`Ctx::path_var_used`).
fn run(
    command: &str,
    home: &str,
    limits: &Limits,
    vars: Option<&dyn PathVars>,
) -> (Analysis, BTreeMap<String, PathValue>) {
    with_path_regexes(limits, |re| {
        let work = Work::new(work_limit(command), extra_limit(command), Reading::Bash5);
        let mut ctx = Ctx::new(home, re, work);
        ctx.path_vars = vars;
        ctx.collect(command, false, 0);
        for reading in [Reading::Exact, Reading::Wide] {
            if ctx.halted() || !ctx.work.paren_lines {
                break;
            }
            ctx.next_pass(reading);
            ctx.collect(command, false, 0);
        }
        // PE-1 to PE-6: a command it cannot prove; PE-1: positional parameters read in place but set some
        // other way, or a function so read run some other way; carve-out (a): a directory prefix read through
        // in a command outside the allowlist; PE-4: a value the analysis cannot see, with anything evaluated as
        // an expression or subscript
        // G0-FP (audit C): a subscript shape in a data program's arguments, in a command that could carry
        // it to a place the shell evaluates
        let data_words_stop = if ctx.data_words {
            data_words_blocker(
                command,
                &ctx.entries,
                &ctx.alternates,
                !ctx.arith_texts.is_empty(),
                ctx.substituted,
            )
        } else {
            None
        };
        // Re-review R2: a substitution's output and the file names a glob gives are values the analysis cannot
        // see too, wherever they land (`x=$(cat t); (( x ))`, `(( x = $(cat t) ))`, `for f in *; do (( f ));
        // done`). No tracking of which name holds what (a literal value can name another variable: `y=x`).
        // Every substitution counts, even one meant to print only digits (`$(date +%s)`): re-review 3 reverted
        // that exception (lead ruling Q1), since a function, a trap, an alias, a search path or a zsh
        // expansion can take the producer's name
        let unseen_other = ctx.substituted || ctx.unseen_substituted || ctx.glob_values;
        let unseen = unseen_other || unseen_values(&ctx.entries);
        let evaluated = unseen && evaluates_values(&ctx.entries, !ctx.arith_texts.is_empty());
        // a command that reads input is named on its own (`READ_VALUE_STOP`); one that holds a substitution or a
        // glob but no such command keeps `UNSEEN_VALUE_STOP`; both together stay unnamed, as before
        let reads_input = ctx
            .entries
            .iter()
            .any(|e| matches!(e.prog.as_str(), "read" | "mapfile" | "readarray" | "select"));
        let unseen_stop = evaluated
            .then(|| match (unseen_values(&ctx.entries), unseen_other) {
                (false, _) => Some(UNSEEN_VALUE_STOP),
                (true, false) if reads_input => Some(READ_VALUE_STOP),
                _ => None,
            })
            .flatten()
            .map(str::to_string);
        let unproven = ctx.unproven
            || (ctx.positional && sets_positionals(&ctx.entries))
            || !calls_only_direct(&ctx.entries, &ctx.alternates, &ctx.function_calls)
            || (!ctx.prefix_names.is_empty()
                && !prefixes_allowed(command, &ctx.entries, &ctx.prefix_names))
            || evaluated
            || data_words_stop.is_some()
            // audit 2 (L): `time (cmd)` read as a subshell, with a way to make `time` a program in the command
            || (ctx.time_group && time_demoted(&ctx.entries))
            // review I1: a name made an integer, and an assignment whose value is not digits and signs (or a
            // name set from input)
            || (ctx.integer_declared && ctx.nonliteral_assignment.is_some());
        let integer_stop = ctx
            .integer_stop
            .or_else(|| ctx.nonliteral_assignment.filter(|_| ctx.integer_declared));
        // Audit `g0-fragment`: the fragment follows the same priority as the named stop. A data-words
        // stop carries its own word; an integer assignment or a halt carries the one recorded in `ctx`.
        let named_stop = data_words_stop
            .as_ref()
            .map(|s| s.cause.clone())
            .or(integer_stop.clone())
            .or(unseen_stop);
        let stop_fragment = data_words_stop
            .as_ref()
            .and_then(|s| s.fragment.clone())
            .or_else(|| ctx.stop_fragment.clone());
        let analysis = Analysis {
            entries: ctx.entries,
            groups: ctx.groups,
            incomplete: ctx.incomplete || unproven,
            alternates: ctx.alternates,
            // only a stop names a cause (`incomplete` is then set too)
            halt_cause: ctx.halt_cause,
            named_stop,
            stop_fragment,
        };
        (analysis, ctx.path_var_used)
    })
}

/// Flatten `command` into the entries that run (guard_rules.py `_analyze(command, home)`).
pub fn analyze(command: &str, home: &str) -> Analysis {
    analyze_with(command, home, &Limits::default())
}
