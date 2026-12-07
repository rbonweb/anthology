//! Path matching for G3 and G6 (GD1): guard_rules.py from `_GLOB_CHARS` through
//! `_code_hits_profile`, plus the tool-input walkers `_path_strings`, `_code_strings` and
//! `_search_roots`.
//!
//! `_expand` and `_normalize` are anthology-shell's (`expand_home`, `normalize_path`): one
//! implementation for the tracked `cd` directory and the rules (lane notes). Their fancy-regex
//! patterns (`_HOME_VAR`, `_TILDE_USER`) run under the check's backtrack limit; hitting it is a
//! [`Limit`] (GC-16). `_ESCAPED_SPACE` is a linear scan ([`unescape_spaces`]).
//!
//! **Past Python's caps** (owner direction, fail closed; D-8 "Rust stricter"): Python stops
//! reading a tool input below 12 nested levels, skips a word over 4096 code points, keeps 32
//! brace expansions and expands braces for 4 rounds, and allows what it did not read. With
//! `strict` (production) Rust reads the whole input and every word, whatever its length, and
//! expands braces fully on top of Python's expansions (a union, so Rust never allows what
//! Python blocks). Only a brace expansion too large to check ([`BRACE_MAX_RESULTS`],
//! [`BRACE_MAX_BYTES`]) is left unread; it marks the check [`Paths::capped`], and `check`
//! blocks it as too complex (G0), except in the code keys of a tool input (`code`, `script`, ...):
//! that text is code, not a shell word, so a word too large to expand is read with each brace
//! group as one `*` ([`brace_groups_as_globs`]), not blocked ([`Paths::code_hits_profile`]). Under a relative or empty home, a G3 path that uses the home
//! (or a relative `cd` directory) is also read against an absolute stand-in for it
//! ([`STANDIN_HOME`]), so a profile under that home is found wherever the home really is.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use anthology_pycompat::json::Value;
use anthology_pycompat::str as pystr;
use anthology_pycompat::{fnmatch, path as pypath, quote};
use anthology_shell::{Limits, expand_with, normalize_with};

use crate::data::{KEY_ROOTS, PREFIX_VARIANTS, PROFILE_ROOTS};
use crate::rules::{Limit, any_of, either};

/// `_MAX_WALK_DEPTH`: nested dict/list values read in a tool input.
pub(crate) const MAX_WALK_DEPTH: usize = 12;
/// `_MAX_PATH_STRING`: longer words (in code points) are not read as paths.
pub(crate) const MAX_PATH_STRING: usize = 4096;
/// Strict: the backtrack budget of `_HOME_VAR` and `_TILDE_USER` per byte of a word longer
/// than [`MAX_PATH_STRING`]. Both patterns are linear (a step or two per position), so the
/// default limit would stop a long ordinary word near a million bytes; scaled, it still only
/// stops a pattern that backtracks.
const STEPS_PER_BYTE: usize = 8;
/// `_expand_braces`'s default `limit` and its round count.
const BRACE_LIMIT: usize = 32;
const BRACE_ROUNDS: usize = 4;
/// Strict brace expansion: more results than this, or more bytes than [`BRACE_MAX_BYTES`], or
/// more rounds than [`BRACE_MAX_ROUNDS`], is too large to check (the check is capped).
pub(crate) const BRACE_MAX_RESULTS: usize = 4096;
pub(crate) const BRACE_MAX_BYTES: usize = 8 << 20;
const BRACE_MAX_ROUNDS: usize = 64;
/// Strict, under a relative or empty home: the absolute folder the home is read under, and the
/// one a relative `cd` directory is read under. No real path holds the NUL, so a profile
/// sequence found below one is in the home (or the directory) itself.
const STANDIN_HOME: &str = "/\u{0}home";
const STANDIN_CWD: &str = "/\u{0}cwd";

/// `_MEMORY_COMPONENTS`.
const MEMORY_SEQUENCES: &[&[&str]] = &[&[".claude", "memory"], &[".claude", "agent-memory"]];

/// `_CODE_PUNCTUATION`: stripped from both ends of a code word.
const CODE_PUNCTUATION: &[char] = &[
    '(', ')', '[', ']', '{', '}', '<', '>', ',', ';', '\'', '"', '`',
];

/// A Python pattern without look-around, compiled once (`pycompat::re`, so classes and
/// IGNORECASE mean what they mean in Python).
fn plain(py: &str, ignorecase: bool) -> anthology_pycompat::re::Regex {
    anthology_pycompat::re::compile(py, ignorecase)
        .unwrap_or_else(|e| panic!("guard pattern {py:?} does not compile: {e}"))
}

/// Pycompat search that cannot hit a limit (a plain pattern).
fn search(re: &anthology_pycompat::re::Regex, text: &str) -> bool {
    re.is_match(text).unwrap_or(true)
}

static ENCODED_FILE_URL: std::sync::LazyLock<anthology_pycompat::re::Regex> =
    std::sync::LazyLock::new(|| {
        // re.IGNORECASE | re.DOTALL, used with `.match` (anchored at the start).
        anthology_pycompat::re::compile_with(
            r"\Afile:.*%[0-9a-f]{2}",
            anthology_pycompat::re::Flags {
                ignorecase: true,
                dotall: true,
                ..Default::default()
            },
        )
        .unwrap_or_else(|e| panic!("_ENCODED_FILE_URL: {e}"))
    });
static CODE_ROOT_HINT: std::sync::LazyLock<anthology_pycompat::re::Regex> =
    std::sync::LazyLock::new(|| plain(r"librar|config|chrom|google|[*?\[]", true));
static CODE_LITERAL: std::sync::LazyLock<anthology_pycompat::re::Regex> =
    std::sync::LazyLock::new(|| plain("'([^']*)'|\"([^\"]*)\"|`([^`]*)`", false));
static BRACE_ALTERNATIVES: std::sync::LazyLock<anthology_pycompat::re::Regex> =
    std::sync::LazyLock::new(|| plain(r"\{([^{}]*,[^{}]*)\}", false));

/// How [`Paths::words_hit_with`] reads a brace group in a word.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Braces {
    /// A shell word: bash expands the groups, so a protected path hidden behind more expansions than
    /// can be listed makes the check too large to read ([`Paths::capped`]).
    Shell,
    /// Code in a tool input or an interpreter's argument: not a shell word. A word too large to
    /// expand is also read with each group as one `*` ([`brace_groups_as_globs`]), and nothing blocks.
    Code,
}

/// What the path predicates share during one check: the home, the limits, the profile
/// sequences, `home`'s own components and a cache of compiled glob patterns (Python's
/// `fnmatch` caches them too).
pub(crate) struct Paths<'a> {
    pub(crate) home: &'a str,
    limits: &'a Limits,
    profile: Vec<(Vec<String>, bool)>,
    /// The helper key folder (G7): [`KEY_ROOTS`], each component matched whole.
    key: Vec<(Vec<String>, bool)>,
    memory: Vec<(Vec<String>, bool)>,
    /// `[c for c in _normalize(home, home, None).split("/") if c] if home else []`.
    home_comps: Result<Vec<String>, Limit>,
    globs: RefCell<HashMap<String, Option<fnmatch::Pattern>>>,
    /// Production's readings past Python's caps (module docs); `false` is Python's.
    pub(crate) strict: bool,
    /// Something was too large to read (strict only): `check` blocks as too complex.
    pub(crate) capped: Cell<bool>,
    /// Strict, under a relative or empty home: [`STANDIN_HOME`] joined with the home, and its
    /// components (`home_comps` for it).
    standin: Option<(String, Result<Vec<String>, Limit>)>,
    /// The code texts last scanned for candidates, and what the scan found: G3 and G7 read the
    /// same code one after the other, and the scan is most of the cost of a large script.
    code_scan: RefCell<Option<CodeScan>>,
    /// Test only: how many times a set of code texts was scanned for candidates.
    #[cfg(test)]
    pub(crate) candidate_scans: Cell<usize>,
}

/// The candidates of a set of code texts: the set, and whether a text was too large to scan.
#[derive(Clone)]
struct CodeScan {
    texts: Vec<String>,
    candidates: Rc<HashSet<String>>,
    limited: bool,
}

impl<'a> Paths<'a> {
    pub(crate) fn new(home: &'a str, limits: &'a Limits, strict: bool) -> Paths<'a> {
        // `_PROFILE_COMPONENTS`: lowercased components, and whether the last one is matched as
        // a prefix (`google-chrome-beta`).
        let profile = PROFILE_ROOTS
            .iter()
            .map(|root| {
                let comps = pystr::lower(root).split('/').map(str::to_string).collect();
                (comps, root.starts_with(".config/"))
            })
            .collect();
        // the same shape as `profile`, never a prefix: `anthology-helperx` is another folder
        let key = KEY_ROOTS
            .iter()
            .map(|root| {
                let comps = pystr::lower(root).split('/').map(str::to_string).collect();
                (comps, false)
            })
            .collect();
        let comps_of = |home: &str| {
            normalize_with(home, home, None, limits)
                .map(|h| {
                    h.split('/')
                        .filter(|c| !c.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .map_err(|_| Limit)
        };
        let home_comps = if home.is_empty() {
            Ok(Vec::new())
        } else {
            comps_of(home)
        };
        let standin = (strict && !home.starts_with('/')).then(|| {
            let h = if home.is_empty() {
                STANDIN_HOME.to_string()
            } else {
                format!("{STANDIN_HOME}/{home}")
            };
            let comps = comps_of(&h);
            (h, comps)
        });
        let memory = MEMORY_SEQUENCES
            .iter()
            .map(|seq| (seq.iter().map(|c| (*c).to_string()).collect(), false))
            .collect();
        Paths {
            home,
            limits,
            profile,
            key,
            memory,
            home_comps,
            globs: RefCell::new(HashMap::new()),
            strict,
            capped: Cell::new(false),
            standin,
            code_scan: RefCell::new(None),
            #[cfg(test)]
            candidate_scans: Cell::new(0),
        }
    }

    /// How deep the tool-input walkers read: Python's [`MAX_WALK_DEPTH`], or all of it.
    pub(crate) fn walk_depth(&self) -> Option<usize> {
        (!self.strict).then_some(MAX_WALK_DEPTH)
    }

    /// Strict, under a relative or empty home ([`Paths::standin`]): `_is_profile_path` (G3) or
    /// `_is_memory_path` (G6) read against the stand-in home, for a candidate that uses the home
    /// or resolves against a relative `cd` directory (read under [`STANDIN_CWD`]). Python reads
    /// such a path as relative, from its start only, so `~/.config/chromium` under
    /// `HOME=relative/home` was not a profile, nor `~/.claude/memory/a.md` a memory path. A home
    /// path that climbs out of the stand-in home (`~/../..`) leads somewhere unknown: a
    /// [`Limit`]. A relative path that only climbs out of the `cd` directory (`cd ..`) keeps
    /// Python's reading, as it does under an absolute home.
    fn standin_hit(
        &self,
        candidate: &str,
        cwd: Option<&str>,
        sequences: &[(Vec<String>, bool)],
        profile: bool,
        anywhere: bool,
    ) -> Result<bool, Limit> {
        let Some((home, comps)) = &self.standin else {
            return Ok(false);
        };
        let limits = self.limits_for(candidate);
        // `_expand` with a marker home: the marker shows up only where the home is used.
        let marked = expand_with(candidate, "\0", &limits).map_err(|_| Limit)?;
        let uses_home = marked.matches('\0').count() > candidate.matches('\0').count();
        let expanded = expand_with(candidate, home, &limits).map_err(|_| Limit)?;
        let relative = !expanded.starts_with('/');
        let relative_cwd = cwd.filter(|c| !c.is_empty() && !c.starts_with('/'));
        if !uses_home && !(relative && relative_cwd.is_some()) {
            return Ok(false);
        }
        let base = match cwd.filter(|c| !c.is_empty()) {
            Some(c) if c.starts_with('/') => c.to_string(),
            Some(c) => format!("{STANDIN_CWD}/{c}"),
            None => STANDIN_CWD.to_string(),
        };
        let path = normalize_with(candidate, home, Some(&base), &limits).map_err(|_| Limit)?;
        if !path.contains('\0') {
            return if uses_home { Err(Limit) } else { Ok(false) };
        }
        // `_is_memory_path` passes no home components (as Python does)
        let comps: &[String] = if profile {
            comps.as_ref().map_err(|_| Limit)?
        } else {
            &[]
        };
        Ok(self.contains_sequence(&path, sequences, comps, anywhere))
    }

    /// `_normalize(path, home, cwd)`.
    fn normalize(&self, path: &str, cwd: Option<&str>) -> Result<String, Limit> {
        normalize_with(path, self.home, cwd, &self.limits_for(path)).map_err(|_| Limit)
    }

    /// The limits for reading `path`: the check's, with the backtrack limit scaled to a long
    /// word in strict mode ([`STEPS_PER_BYTE`]).
    fn limits_for(&self, path: &str) -> Limits {
        let mut limits = *self.limits;
        if self.strict && path.len() > MAX_PATH_STRING {
            let scaled = path.len().saturating_mul(STEPS_PER_BYTE);
            limits.backtrack_limit = limits.backtrack_limit.max(scaled);
        }
        limits
    }

    /// `_component_matches(candidate, protected, prefix)`.
    fn component_matches(&self, candidate: &str, protected: &str, prefix: bool) -> bool {
        if candidate.contains(['*', '?', '[']) {
            let mut globs = self.globs.borrow_mut();
            let pattern = globs
                .entry(candidate.to_string())
                .or_insert_with(|| fnmatch::compile(candidate));
            // `except re.error: return False`: a pattern Python cannot compile matches nothing.
            let Some(pattern) = pattern else {
                return false;
            };
            let variants: &[&str] = if prefix { &PREFIX_VARIANTS } else { &[""] };
            return variants
                .iter()
                .any(|v| pattern.matches(&format!("{protected}{v}")));
        }
        if prefix {
            candidate.starts_with(protected)
        } else {
            candidate == protected
        }
    }

    /// `_contains_sequence(path, sequences, prefix_flags, home_comps, anywhere)`.
    fn contains_sequence(
        &self,
        path: &str,
        sequences: &[(Vec<String>, bool)],
        home_comps: &[String],
        anywhere: bool,
    ) -> bool {
        let comps: Vec<&str> = path
            .split('/')
            .filter(|c| !c.is_empty() && *c != ".")
            .collect();
        let absolute = path.starts_with('/');
        let mut leading = 0;
        if !absolute {
            while leading < comps.len() && (comps[leading] == ".." || comps[leading].contains('$'))
            {
                leading += 1;
            }
        }
        let last_start = if absolute || anywhere {
            comps.len()
        } else {
            leading
        };
        for (sequence, prefix) in sequences {
            let size = sequence.len();
            if comps.len() < size {
                continue;
            }
            let end = last_start.min(comps.len() - size);
            for start in 0..=end {
                let window = &comps[start..start + size];
                let matched = window
                    .iter()
                    .zip(sequence.iter())
                    .enumerate()
                    .all(|(k, (c, p))| self.component_matches(c, p, *prefix && k == size - 1));
                if !matched {
                    continue;
                }
                let wildcard_only = window
                    .iter()
                    .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '*' || ch == '?'));
                if !wildcard_only {
                    return true;
                }
                if absolute && is_home_dir(&comps[..start], home_comps) {
                    return true;
                }
            }
        }
        false
    }

    /// Strict, a candidate longer than Python's [`MAX_PATH_STRING`] (which Python never read):
    /// whether it can name one of `sequences` at all, a necessary condition checked in one scan
    /// so a long ordinary word stays cheap. A window's last component equals (or starts with)
    /// the sequence's last one, and comes from the candidate's text, the home or the `cd`
    /// directory: so without a glob, a `$` or a `~` (which splice the home into a component),
    /// the protected text must start a component of the candidate (at its start or after a `/`
    /// or a backslash), or appear in the home or the directory.
    fn long_word_may_hit(
        &self,
        candidate: &str,
        cwd: Option<&str>,
        sequences: &[(Vec<String>, bool)],
    ) -> bool {
        if candidate.contains(['*', '?', '[', '$', '~'])
            || self.home.contains(['*', '?', '['])
            || cwd.is_some_and(|c| c.contains(['*', '?', '[']))
        {
            return true;
        }
        let lowered = pystr::lower(candidate);
        let home = pystr::lower(self.home);
        let cwd = pystr::lower(cwd.unwrap_or(""));
        sequences.iter().any(|(sequence, _)| {
            let Some(last) = sequence.last().map(String::as_str) else {
                return true;
            };
            home.contains(last)
                || cwd.contains(last)
                || lowered
                    .match_indices(last)
                    .any(|(at, _)| at == 0 || matches!(lowered.as_bytes()[at - 1], b'/' | b'\\'))
        })
    }

    /// Strict: whether every brace expansion of `piece` is one path component that cannot
    /// complete a protected sequence, so the full expansion can be skipped. Expanding only
    /// deletes text, so a piece with no `/` or backslash expands to text with none; without a
    /// `~` or a `$` no home is spliced in. That text normalizes to one component, and every
    /// profile and memory sequence has at least two: the rest of a window would have to come
    /// from the `cd` directory, so no component of it may match a sequence's component. This is
    /// what keeps JSON and dict literals in commands (`curl -d '[{"a":1,"b":2}, …]'`) from
    /// multiplying out to the brace cap.
    fn one_component(&self, piece: &str, cwd: Option<&str>) -> bool {
        if piece.contains(['/', '\\', '~', '$']) {
            return false;
        }
        let Some(cwd) = cwd.filter(|c| !c.is_empty()) else {
            return true;
        };
        let lowered = pystr::lower(cwd);
        !lowered.split('/').any(|comp| {
            comp.contains(['*', '?', '['])
                || self
                    .profile
                    .iter()
                    .chain(&self.key)
                    .chain(&self.memory)
                    .any(|(sequence, prefix)| {
                        let last = sequence.len() - 1;
                        sequence
                            .iter()
                            .enumerate()
                            .any(|(k, p)| self.component_matches(comp, p, *prefix && k == last))
                    })
        })
    }

    /// Strict: the brace expansions of `piece` that [`expand_braces_fully`] found too many to
    /// list, read one path component at a time, or `None` when that reading does not apply.
    ///
    /// It applies when no brace holds a `/` or a backslash, so every group lies inside one
    /// component and the expansions are the product of each component's own expansions. A
    /// protected sequence is matched one component at a time ([`Paths::contains_sequence`]),
    /// so a component's value matters only through whether it can match a protected component
    /// or the home: a value that holds no protected component's text, no home component's
    /// text, is not empty, `.` or `..`, and holds no glob, `~`, `$`, backslash or `%` matches
    /// nothing, wherever it stands, just as every other such value does. Each component's
    /// values are expanded on their own, every such value is replaced by one stand-in, and
    /// the product of what is left is listed. That list names a protected path exactly when
    /// the full expansion does; it is `None` past [`BRACE_MAX_RESULTS`] as well. A document or
    /// a script with many small groups (`servers-{dark,light}-{1440,1280}.png` lines in one
    /// word) is then read in full instead of being too large to check.
    fn expand_by_component(&self, piece: &str) -> Option<Vec<String>> {
        let mut depth = 0usize;
        for c in piece.chars() {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                '/' | '\\' if depth > 0 => return None,
                _ => {}
            }
        }
        let mut needles: Vec<String> = self
            .profile
            .iter()
            .chain(&self.key)
            .chain(&self.memory)
            .flat_map(|(sequence, _)| sequence.iter().map(|c| pystr::lower(c)))
            .collect();
        let homes = [
            Some(&self.home_comps),
            self.standin.as_ref().map(|(_, c)| c),
        ];
        for comps in homes.into_iter().flatten() {
            needles.extend(comps.as_ref().ok()?.iter().map(|c| pystr::lower(c)));
        }
        needles.retain(|n| !n.is_empty());
        let matters = |value: &str| {
            let lowered = pystr::lower(value);
            matches!(value, "" | "." | "..")
                || value.contains(['*', '?', '[', ']', '~', '$', '\\', '%'])
                || needles.iter().any(|n| lowered.contains(n.as_str()))
        };
        const STAND_IN: &str = "x";
        let mut product = vec![String::new()];
        for (k, component) in piece.split('/').enumerate() {
            let mut values: Vec<String> = Vec::new();
            for value in expand_braces_fully(component)? {
                let value = if matters(&value) {
                    value
                } else {
                    STAND_IN.to_string()
                };
                if !values.contains(&value) {
                    values.push(value);
                }
            }
            let longest = values.iter().map(String::len).max().unwrap_or(0);
            let widest = product.iter().map(String::len).max().unwrap_or(0) + 1 + longest;
            let count = product.len().saturating_mul(values.len());
            if count > BRACE_MAX_RESULTS || count.saturating_mul(widest) > BRACE_MAX_BYTES {
                return None;
            }
            product = product
                .iter()
                .flat_map(|head| {
                    values.iter().map(move |v| match k {
                        0 => v.clone(),
                        _ => format!("{head}/{v}"),
                    })
                })
                .collect();
        }
        Some(product)
    }

    /// Whether a strict check can skip `candidate` ([`Paths::long_word_may_hit`]).
    fn skip_long(
        &self,
        candidate: &str,
        cwd: Option<&str>,
        sequences: &[(Vec<String>, bool)],
    ) -> bool {
        self.strict
            && candidate.len() > MAX_PATH_STRING
            && !self.long_word_may_hit(candidate, cwd, sequences)
    }

    /// `_is_profile_path(candidate, home, cwd, anywhere)`.
    pub(crate) fn is_profile_path(
        &self,
        candidate: &str,
        cwd: Option<&str>,
        anywhere: bool,
    ) -> Result<bool, Limit> {
        self.is_home_sequence_path(candidate, cwd, &self.profile, anywhere)
    }

    /// G7's `_is_profile_path`: whether `candidate` names the helper key folder or something
    /// under it. Read the way a profile path is, minus the channel suffixes.
    pub(crate) fn is_key_path(&self, candidate: &str, cwd: Option<&str>) -> Result<bool, Limit> {
        self.is_home_sequence_path(candidate, cwd, &self.key, false)
    }

    /// [`Paths::is_key_path`] for a word found in code (`anywhere`, as G3 reads code).
    fn is_key_path_in_code(&self, candidate: &str, cwd: Option<&str>) -> Result<bool, Limit> {
        self.is_home_sequence_path(candidate, cwd, &self.key, true)
    }

    /// `_is_profile_path(candidate, home, cwd, anywhere)` for any home-relative `sequences`.
    fn is_home_sequence_path(
        &self,
        candidate: &str,
        cwd: Option<&str>,
        sequences: &[(Vec<String>, bool)],
        anywhere: bool,
    ) -> Result<bool, Limit> {
        let Ok(home_comps) = &self.home_comps else {
            return Err(Limit);
        };
        let candidate = &*unescape_globs(candidate);
        if self.skip_long(candidate, cwd, sequences) {
            return Ok(false);
        }
        let hit = any_of(bases(cwd), |base| {
            let path = self.normalize(candidate, base)?;
            Ok(!path.is_empty() && self.contains_sequence(&path, sequences, home_comps, anywhere))
        });
        either(hit, || {
            self.standin_hit(candidate, cwd, sequences, true, anywhere)
        })
    }

    /// `_is_memory_path(candidate, home, cwd)`.
    pub(crate) fn is_memory_path(&self, candidate: &str, cwd: Option<&str>) -> Result<bool, Limit> {
        if self.skip_long(candidate, cwd, &self.memory) {
            return Ok(false);
        }
        let hit = any_of(bases(cwd), |base| {
            let path = self.normalize(candidate, base)?;
            Ok(!path.is_empty() && self.contains_sequence(&path, &self.memory, &[], false))
        });
        either(hit, || {
            self.standin_hit(candidate, cwd, &self.memory, false, false)
        })
    }

    /// `_words_hit(words, predicate, home, cwd)`.
    pub(crate) fn words_hit<S: AsRef<str>>(
        &self,
        words: &[S],
        cwd: Option<&str>,
        predicate: impl Fn(&Paths<'_>, &str, Option<&str>) -> Result<bool, Limit>,
    ) -> Result<bool, Limit> {
        self.words_hit_with(words, cwd, Braces::Shell, predicate)
    }

    /// [`Paths::words_hit`] for the arguments of an interpreter that were written with no unquoted brace
    /// or comma (`Entry::literal_braces`), most often its inline code (`node -e "..."`): bash expands no
    /// group in them, and the interpreter reads them as code, not as a path. Every group is still read
    /// as an expansion, but one too large to expand is read with each group as one `*` and no longer
    /// makes the check too large to read ([`Braces::Code`]).
    pub(crate) fn code_words_hit<S: AsRef<str>>(
        &self,
        words: &[S],
        cwd: Option<&str>,
        predicate: impl Fn(&Paths<'_>, &str, Option<&str>) -> Result<bool, Limit>,
    ) -> Result<bool, Limit> {
        self.words_hit_with(words, cwd, Braces::Code, predicate)
    }

    /// [`Paths::words_hit`]; `braces` says how a brace group in a word is read (strict only), and
    /// what a brace expansion too large to check means ([`Braces`]).
    fn words_hit_with<S: AsRef<str>>(
        &self,
        words: &[S],
        cwd: Option<&str>,
        braces: Braces,
        predicate: impl Fn(&Paths<'_>, &str, Option<&str>) -> Result<bool, Limit>,
    ) -> Result<bool, Limit> {
        any_of(words, |word| {
            let word = word.as_ref();
            if !self.strict && pystr::char_len(word) > MAX_PATH_STRING {
                return Ok(false);
            }
            any_of(path_candidates(word, self.strict), |piece| {
                // strict: the shell expands a brace group first, so each alternative is also
                // read after an `@`, a glued option or a comma (`curl -d {@FILE,x}`)
                let read_alternatives = self.strict && piece.contains('{');
                let candidates = if !piece.contains('{') {
                    vec![piece]
                } else if self.strict {
                    let mut all = expand_braces(&piece);
                    if !self.one_component(&piece, cwd) {
                        match expand_braces_fully(&piece)
                            .or_else(|| self.expand_by_component(&piece))
                        {
                            Some(full) => all.extend(full),
                            None if braces == Braces::Shell => self.capped.set(true),
                            // not dropped: each group is one `*`, which matches what any
                            // alternative could be, so a protected path still shows
                            None => all.push(brace_groups_as_globs(&piece)),
                        }
                    }
                    all
                } else {
                    expand_braces(&piece)
                };
                any_of(&candidates, |c| {
                    if read_alternatives {
                        any_of(path_candidates(c, true), |p| {
                            predicate(self, p.as_str(), cwd)
                        })
                    } else {
                        predicate(self, c.as_str(), cwd)
                    }
                })
            })
        })
    }

    /// `_code_candidates(text)`, added to `found`.
    fn code_candidates(&self, text: &str, found: &mut HashSet<String>) -> Result<(), Limit> {
        let text = unescape_spaces(text);
        for groups in CODE_LITERAL.captures_iter(&text) {
            let groups = groups.map_err(|_| Limit)?;
            for (s, e) in groups.iter().skip(1).flatten() {
                if e > s {
                    found.insert(pystr::strip_ws(&text[*s..*e]).to_string());
                }
            }
        }
        for piece in text.split(['\'', '"', '`', '\n']) {
            found.insert(pystr::strip_ws(piece).to_string());
        }
        for word in pystr::split_ws(&text) {
            found.insert(word.trim_matches(CODE_PUNCTUATION).to_string());
        }
        found.remove("");
        Ok(())
    }

    /// `_code_hits_profile(texts, home, cwd)`: a profile path spelled inside any of the code
    /// texts (G3). `cap_blocks` is as in [`Paths::words_hit_with`]: `true` for code that a shell
    /// command runs (`python3 -c ...`), `false` for the code keys of a tool input, which are
    /// not a shell word (a JavaScript object literal is not a brace expansion).
    pub(crate) fn code_hits_profile<S: AsRef<str>>(
        &self,
        texts: &[S],
        cwd: Option<&str>,
        cap_blocks: bool,
    ) -> Result<bool, Limit> {
        self.code_hits(
            texts,
            cwd,
            cap_blocks,
            |_| true,
            may_name_profile,
            |p, c, cwd| p.is_profile_path(c, cwd, true),
        )
    }

    /// G7's `_code_hits_profile`: the helper key folder spelled inside any of the code texts.
    /// `cap_blocks` is as in [`Paths::code_hits_profile`].
    pub(crate) fn code_hits_key<S: AsRef<str>>(
        &self,
        texts: &[S],
        cwd: Option<&str>,
        cap_blocks: bool,
    ) -> Result<bool, Limit> {
        self.code_hits(
            texts,
            cwd,
            cap_blocks,
            text_may_name_key,
            may_name_key,
            |p, c, cwd| p.is_key_path_in_code(c, cwd),
        )
    }

    /// The words of `texts` that `may_name` lets through, read with `predicate`. `text_may_name`
    /// tests a whole text first: it must be true whenever any word of that text passes
    /// `may_name`. Every word is a part of its text, so a text that fails it holds no word to
    /// test.
    fn code_hits<S: AsRef<str>>(
        &self,
        texts: &[S],
        cwd: Option<&str>,
        cap_blocks: bool,
        text_may_name: fn(&str) -> bool,
        may_name: fn(&str) -> bool,
        predicate: impl Fn(&Paths<'_>, &str, Option<&str>) -> Result<bool, Limit>,
    ) -> Result<bool, Limit> {
        let CodeScan {
            candidates,
            limited,
            ..
        } = self.scan_code(texts);
        let hit = if texts.iter().any(|t| text_may_name(t.as_ref())) {
            let words: Vec<&String> = candidates.iter().filter(|c| may_name(c)).collect();
            let braces = if cap_blocks {
                Braces::Shell
            } else {
                Braces::Code
            };
            self.words_hit_with(&words, cwd, braces, predicate)
        } else {
            Ok(false)
        };
        if limited {
            either(Err(Limit), || hit)
        } else {
            hit
        }
    }

    /// The candidates of `texts` ([`Paths::code_candidates`] over each). G3 and G7 read the same
    /// code one after the other, so the last scan is kept and handed back for the same texts.
    fn scan_code<S: AsRef<str>>(&self, texts: &[S]) -> CodeScan {
        if let Some(scan) = &*self.code_scan.borrow()
            && scan
                .texts
                .iter()
                .map(String::as_str)
                .eq(texts.iter().map(AsRef::as_ref))
        {
            return scan.clone();
        }
        #[cfg(test)]
        self.candidate_scans.set(self.candidate_scans.get() + 1);
        let mut candidates = HashSet::new();
        let mut limited = false;
        for text in texts {
            if self
                .code_candidates(text.as_ref(), &mut candidates)
                .is_err()
            {
                limited = true;
            }
        }
        let scan = CodeScan {
            texts: texts.iter().map(|t| t.as_ref().to_string()).collect(),
            candidates: Rc::new(candidates),
            limited,
        };
        *self.code_scan.borrow_mut() = Some(scan.clone());
        scan
    }
}

/// `\*` and `\?` read as the glob character itself, in the profile and key-folder checks. A path is read with
/// every backslash as a separator (a Windows path), but a Windows name cannot hold `*` or `?`, so a
/// backslash before one is an escape, as in the regex `/\*.*?\*/` that strips C comments: read as separators
/// it names the glob `/*.*?/*`, which can match a profile folder. A backslash before any other character
/// stays a separator. The known cost: a Windows glob such as `Google\*\User Data` is no longer read as a
/// path through `Google` and a folder.
fn unescape_globs(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains("\\*") || text.contains("\\?") {
        std::borrow::Cow::Owned(text.replace("\\*", "*").replace("\\?", "?"))
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

/// `_ESCAPED_SPACE.sub(" ", text)` (`(?<!\\)\\+ `): every maximal run of backslashes followed by
/// a space becomes one space, however many backslashes escape it. A linear scan: the pattern's
/// look-behind only says the run is maximal, so no regex (and no backtrack limit) is needed.
pub(crate) fn unescape_spaces(text: &str) -> String {
    if !text.contains("\\ ") {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < bytes.len() && bytes[j] == b'\\' {
            j += 1;
        }
        if bytes.get(j) == Some(&b' ') {
            out.push_str(&text[last..i]);
            out.push(' ');
            last = j + 1;
            i = j + 1;
        } else {
            i = j;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// `(None, cwd) if cwd else (None,)`: an empty `cwd` is no `cwd`.
fn bases(cwd: Option<&str>) -> Vec<Option<&str>> {
    match cwd {
        Some(c) if !c.is_empty() => vec![None, Some(c)],
        _ => vec![None],
    }
}

/// `_is_home_dir(comps, home_comps)`: `home`'s components, `/home/<u>`, `/users/<u>` or
/// `/root`.
fn is_home_dir(comps: &[&str], home_comps: &[String]) -> bool {
    (!home_comps.is_empty()
        && comps.len() == home_comps.len()
        && comps.iter().zip(home_comps).all(|(a, b)| a == b))
        || (comps.len() == 2 && (comps[0] == "home" || comps[0] == "users"))
        || comps == ["root"]
}

/// How many times [`hidden_paths`] reads what the last round found: `-d@X`, `type=bind,source=@X`
/// and `--mount=type=bind,source=@X` each need up to three.
const HIDDEN_ROUNDS: usize = 3;

/// What a word part can hide a path behind, each a piece of `part` ([`hidden_paths`]): the text
/// after a leading `<` (`curl -F 'f=<FILE'`), after its first `@` (`curl -d @FILE`,
/// `--data-urlencode n@FILE`), after a glued short option (`grep -fFILE`), and from the first
/// `@`, `/`, `~` or `$` of a bundle of short flags (`tar -xzfFILE`); and each comma-separated
/// piece with the value of its own `key=value` (`--mount type=bind,source=DIR`). Quotes at
/// the ends of a piece are dropped (`f=@"FILE"`): the program reads the value without them.
fn peel(part: &str) -> Vec<&str> {
    let mut found = Vec::new();
    if let Some(rest) = part.strip_prefix('<') {
        found.push(rest);
    }
    if let Some((_, rest)) = part.split_once('@') {
        found.push(rest);
    }
    let mut chars = part.chars();
    if chars.next() == Some('-') && chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        found.push(chars.as_str());
        if let Some(at) = part.find(['@', '/', '~', '$']) {
            found.push(&part[at..]);
        }
    }
    if part.contains(',') {
        for piece in commas_outside_braces(part) {
            found.push(piece);
            if let Some((_, value)) = piece.split_once('=') {
                found.push(value);
            }
        }
    }
    for piece in &mut found {
        *piece = piece.trim_matches(['"', '\'']);
    }
    found
}

/// `part` cut at the commas that are not inside a `{...}` group: the shell expands a group
/// first (`a/{b,.config/chromium}/c` is two paths, not a comma list). A brace left open is not
/// a group, so every comma of such a part cuts it.
fn commas_outside_braces(part: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in part.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                pieces.push(&part[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return part.split(',').collect();
    }
    pieces.push(&part[start..]);
    pieces
}

/// Adds to `parts` what [`peel`] finds in them, and in what it found, for [`HIDDEN_ROUNDS`]
/// rounds. Every find is a piece of a part, so a word with no `/` and no name of a protected
/// folder has none ([`may_name_key`] and [`text_may_name_key`] can still skip it).
fn hidden_paths(parts: &mut Vec<&str>) {
    let mut seen: HashSet<&str> = parts.iter().copied().collect();
    let mut round: Vec<&str> = parts.clone();
    for _ in 0..HIDDEN_ROUNDS {
        let mut found = Vec::new();
        for part in round {
            for piece in peel(part) {
                if seen.insert(piece) {
                    found.push(piece);
                }
            }
        }
        parts.extend(&found);
        round = found;
    }
}

/// `_path_candidates(token)`: the token, the part after its first `=`, the decoded form of a
/// percent-encoded `file:` URL among those, and each `:`-separated piece; empty ones dropped.
/// `strict` (production, D-8 "Rust stricter") also reads what [`hidden_paths`] finds in the
/// token and its part after `=` (after a leading `@`, a glued short option, a comma) as
/// parts of their own, so they are decoded and split on `:` too. Python reads none of those.
pub(crate) fn path_candidates(token: &str, strict: bool) -> Vec<String> {
    let mut parts = vec![token];
    if let Some((_, after)) = token.split_once('=') {
        parts.push(after);
    }
    if strict {
        hidden_paths(&mut parts);
    }
    let mut parts: Vec<String> = parts.into_iter().map(str::to_string).collect();
    let decoded: Vec<String> = parts
        .iter()
        .filter(|p| search(&ENCODED_FILE_URL, p))
        .map(|p| quote::unquote(p))
        .collect();
    parts.extend(decoded);
    let mut pieces = parts.clone();
    for part in &parts {
        if part.contains(':') {
            pieces.extend(part.split(':').map(str::to_string));
        }
    }
    pieces.retain(|p| !p.is_empty());
    pieces
}

/// `_expand_braces(path)`: `a/{b,c}` → `a/b`, `a/c`; four rounds, at most 32 results
/// (`${HOME}` has no comma and is left alone).
pub(crate) fn expand_braces(path: &str) -> Vec<String> {
    let mut results = vec![path.to_string()];
    for _ in 0..BRACE_ROUNDS {
        let mut expanded = Vec::new();
        let mut changed = false;
        for item in &results {
            match BRACE_ALTERNATIVES.captures_at(item, 0) {
                Ok(Some(groups)) => {
                    let (Some((start, end)), Some((gs, ge))) = (groups[0], groups[1]) else {
                        expanded.push(item.clone());
                        continue;
                    };
                    changed = true;
                    for alt in item[gs..ge].split(',') {
                        expanded.push(format!("{}{alt}{}", &item[..start], &item[end..]));
                    }
                }
                _ => expanded.push(item.clone()),
            }
        }
        expanded.truncate(BRACE_LIMIT);
        results = expanded;
        if !changed {
            break;
        }
    }
    results
}

/// Every expansion of `path`'s brace groups, round after round until none is left (no
/// truncation); `None` when that is more than [`BRACE_MAX_RESULTS`] results,
/// [`BRACE_MAX_BYTES`] bytes or [`BRACE_MAX_ROUNDS`] rounds.
pub(crate) fn expand_braces_fully(path: &str) -> Option<Vec<String>> {
    let mut results = vec![path.to_string()];
    for _ in 0..BRACE_MAX_ROUNDS {
        let mut expanded = Vec::new();
        let mut bytes = 0usize;
        let mut changed = false;
        for item in &results {
            let groups = match BRACE_ALTERNATIVES.captures_at(item, 0) {
                Ok(Some(groups)) => groups,
                _ => {
                    bytes += item.len();
                    expanded.push(item.clone());
                    continue;
                }
            };
            let (Some((start, end)), Some((gs, ge))) = (groups[0], groups[1]) else {
                bytes += item.len();
                expanded.push(item.clone());
                continue;
            };
            changed = true;
            for alt in item[gs..ge].split(',') {
                bytes += start + alt.len() + (item.len() - end);
                if expanded.len() >= BRACE_MAX_RESULTS || bytes > BRACE_MAX_BYTES {
                    return None;
                }
                expanded.push(format!("{}{alt}{}", &item[..start], &item[end..]));
            }
        }
        results = expanded;
        if !changed {
            return Some(results);
        }
    }
    None
}

/// `path` with every brace group that has a comma (innermost first, so a nested one too) read as
/// one `*`: a glob that stands for any of its alternatives. One linear pass, no expansion. A group
/// without a comma stays as written; an unmatched brace stays.
pub(crate) fn brace_groups_as_globs(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    // for each open brace: where its text starts in `out`, and whether a comma is in it
    let mut open: Vec<(usize, bool)> = Vec::new();
    for c in path.chars() {
        match c {
            '{' => {
                open.push((out.len(), false));
                out.push(c);
            }
            ',' => {
                if let Some(top) = open.last_mut() {
                    top.1 = true;
                }
                out.push(c);
            }
            '}' => match open.pop() {
                Some((start, true)) => {
                    out.truncate(start);
                    out.push('*');
                }
                _ => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out
}

/// `_may_name_profile(candidate)`: a separator (`/`, a backslash or an encoded `%2F`) and a
/// root-like word or a glob.
fn may_name_profile(candidate: &str) -> bool {
    (candidate.contains(['/', '\\']) || pystr::lower(candidate).contains("%2f"))
        && search(&CODE_ROOT_HINT, candidate)
}

/// [`may_name_profile`] for the key folder: a separator (or an encoded `%2F`) and the folder's
/// name, a glob or brace group (`{anthology-,x}helper`), or a `$` or `~` that splices in a home. G3's root hint (`config`, `chrom`) is
/// not used: a relative word such as `anthology-helper/k.env` has no `config` in it.
fn may_name_key(candidate: &str) -> bool {
    let lowered = pystr::lower(candidate);
    (candidate.contains(['/', '\\']) || lowered.contains("%2f"))
        && (candidate.contains(KEY_SPLICE) || names_key(&lowered))
}

/// Characters that make a word read as a pattern or splice in a home: a glob, a brace group, `$`
/// or `~`. A word with one can name the key folder without spelling it.
const KEY_SPLICE: [char; 6] = ['*', '?', '[', '{', '$', '~'];

/// Whether `lowered` spells the name of a key folder ([`KEY_ROOTS`], its last component).
fn names_key(lowered: &str) -> bool {
    KEY_ROOTS.iter().any(|root| {
        root.rsplit('/')
            .next()
            .is_some_and(|last| lowered.contains(last))
    })
}

/// [`may_name_key`] for a whole code text, read before its words are: every word is a part of
/// the text, so a text with no splice character and no key folder name holds no word that
/// passes. One scan of the text instead of one per word.
fn text_may_name_key(text: &str) -> bool {
    search(&KEY_TEXT_HINT, text)
}

/// [`text_may_name_key`]'s pattern: the folder name of [`KEY_ROOTS`] in any case, or a
/// [`KEY_SPLICE`] character. One pass over the text, with no lowered copy of it.
static KEY_TEXT_HINT: std::sync::LazyLock<anthology_pycompat::re::Regex> =
    std::sync::LazyLock::new(|| {
        let mut names = String::new();
        for root in KEY_ROOTS {
            for c in root.rsplit('/').next().unwrap_or(root).chars() {
                if !(c.is_alphanumeric() || c == '-' || c == '_') {
                    names.push('\\');
                }
                names.push(c);
            }
            names.push('|');
        }
        plain(&format!(r"{names}[*?\[{{$~]"), true)
    });

/// `_PATH_KEY_WORDS`.
const PATH_KEY_WORDS: &[&str] = &[
    "path",
    "file",
    "dir",
    "folder",
    "uri",
    "url",
    "pattern",
    "glob",
    "source",
    "src",
    "dest",
    "destination",
    "target",
    "location",
    "root",
    "cwd",
];

/// `_path_strings(value, skip)`: strings under path-like keys at any depth (lists included);
/// keys in `skip` are never read. `max_depth` is Python's cap ([`Paths::walk_depth`]); `None`
/// reads the whole value. Iterative, so any depth is safe; the order is Python's.
pub(crate) fn path_strings<'v>(
    value: &'v Value,
    skip: &[&str],
    max_depth: Option<usize>,
    out: &mut Vec<&'v str>,
) {
    let mut stack = vec![(value, false, 0usize)];
    while let Some((value, in_path_key, depth)) = stack.pop() {
        if max_depth.is_some_and(|m| depth > m) {
            continue;
        }
        match value {
            Value::Str(s) if in_path_key => out.push(s),
            Value::Object(map) => {
                let start = stack.len();
                for (key, item) in map.iter() {
                    if skip.contains(&key) {
                        continue;
                    }
                    let path_like = in_path_key || {
                        let lowered = pystr::lower(key);
                        PATH_KEY_WORDS.iter().any(|w| lowered.contains(w))
                    };
                    stack.push((item, path_like, depth + 1));
                }
                stack[start..].reverse();
            }
            Value::Array(items) => {
                let start = stack.len();
                stack.extend(items.iter().map(|item| (item, in_path_key, depth + 1)));
                stack[start..].reverse();
            }
            _ => {}
        }
    }
}

/// `_CODE_KEYS`.
const CODE_KEYS: &[&str] = &["script", "code", "expression", "func", "fn"];

/// `_code_strings(value)`: strings under keys named `script`, `code`, `expression`, `func` or
/// `fn`, at any depth (code a tool runs). `max_depth` as in [`path_strings`].
pub(crate) fn code_strings<'v>(value: &'v Value, max_depth: Option<usize>, out: &mut Vec<&'v str>) {
    let mut stack = vec![(value, false, 0usize)];
    while let Some((value, in_code_key, depth)) = stack.pop() {
        if max_depth.is_some_and(|m| depth > m) {
            continue;
        }
        match value {
            Value::Str(s) if in_code_key => out.push(s),
            Value::Object(map) => {
                let start = stack.len();
                for (key, item) in map.iter() {
                    let code_key = in_code_key || CODE_KEYS.contains(&pystr::lower(key).as_str());
                    stack.push((item, code_key, depth + 1));
                }
                stack[start..].reverse();
            }
            Value::Array(items) => {
                let start = stack.len();
                stack.extend(items.iter().map(|item| (item, in_code_key, depth + 1)));
                stack[start..].reverse();
            }
            _ => {}
        }
    }
}

/// `_search_roots(tool_input, keys)`: Glob/Grep's `path` joined with each pattern key's value.
pub(crate) fn search_roots(input: &Value, keys: &[&str]) -> Vec<String> {
    let Some(Value::Str(base)) = input.as_object().and_then(|o| o.get("path")) else {
        return Vec::new();
    };
    keys.iter()
        .filter_map(|k| match input.as_object().and_then(|o| o.get(k)) {
            Some(Value::Str(p)) => Some(pypath::join(base, p)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_candidates_split_on_equals_and_colons_and_decode_file_urls() {
        for strict in [false, true] {
            assert_eq!(
                path_candidates("a=b:c", strict),
                ["a=b:c", "b:c", "a=b", "c", "b", "c"]
            );
            assert_eq!(
                path_candidates("file:%2Fx", strict),
                ["file:%2Fx", "file:/x", "file", "%2Fx", "file", "/x"]
            );
            // other URLs are not decoded
            assert_eq!(path_candidates("q%2Fx", strict), ["q%2Fx"]);
            assert!(path_candidates("", strict).is_empty());
        }
    }

    #[test]
    fn path_candidates_read_past_an_at_a_glued_short_option_and_commas() {
        let has = |token: &str, path: &str| {
            path_candidates(token, true).iter().any(|c| c == path)
                && !path_candidates(token, false).iter().any(|c| c == path)
        };
        assert!(has("@/x/y", "/x/y"));
        assert!(has("f=@/x/y", "/x/y"));
        assert!(has("--data-binary=@/x/y", "/x/y"));
        assert!(has("-f/x/y", "/x/y"));
        assert!(has("-d@/x/y", "/x/y"));
        assert!(has("-v/x/y:/k", "/x/y"));
        assert!(has("type=bind,source=/x/y,target=/k", "/x/y"));
        assert!(has("--mount=type=bind,source=/x/y", "/x/y"));
        assert!(has("--mount=type=bind,source=@/x/y", "/x/y"));
        assert!(has("a,/x/y", "/x/y"));
        // a comma inside a brace group does not split it: the shell expands the group first
        assert!(has("source=/x/{y,z},target=/k", "/x/{y,z}"));
        assert_eq!(
            path_candidates("a/{b,.config/chromium}/c", true),
            ["a/{b,.config/chromium}/c"]
        );
        // a brace left open is not a group
        assert!(has("{x,/x/y", "/x/y"));
        // bundled short flags, a `<` and a name before the `@`, quotes inside the word
        assert!(has("-sd@/x/y", "/x/y"));
        assert!(has("-sSd@/x/y", "/x/y"));
        assert!(has("-rnf/x/y", "/x/y"));
        assert!(has("-xzf~/x", "~/x"));
        assert!(has("-xzf$HOME/x", "$HOME/x"));
        assert!(has("f=</x/y", "/x/y"));
        assert!(has("n@/x/y", "/x/y"));
        assert!(has("f=@\"/x/y\"", "/x/y"));
        assert!(has("f=@'/x/y'", "/x/y"));
        assert!(has("type=bind,\"source=/x/y\",target=/k", "/x/y"));
        assert!(has("type=bind,source=\"/x/y\",target=/k", "/x/y"));
        assert_eq!(path_candidates("user@host", true), ["user@host", "host"]);
        // Python's reading (not strict) finds none of them; a plain word gains nothing
        assert_eq!(path_candidates("a,b", false), ["a,b"]);
        assert_eq!(path_candidates("-la", false), ["-la"]);
        assert_eq!(path_candidates("@/x/y", false), ["@/x/y"]);
        assert_eq!(path_candidates("a,b", true), ["a,b", "a", "b"]);
        assert_eq!(path_candidates("-la", true), ["-la", "a"]);
        assert_eq!(path_candidates("--long", true), ["--long"]);
        assert_eq!(path_candidates("-", true), ["-"]);
        assert_eq!(path_candidates("a@b.com", true), ["a@b.com", "b.com"]);
        assert_eq!(path_candidates("@", true), ["@"]);
    }

    #[test]
    fn braces_expand_four_rounds_and_at_most_32() {
        assert_eq!(expand_braces("a/{b,c}/d"), ["a/b/d", "a/c/d"]);
        assert_eq!(expand_braces("${HOME}/x"), ["${HOME}/x"]);
        assert_eq!(expand_braces("{a,b}{c,d}"), ["ac", "ad", "bc", "bd"]);
        let many = "{a,b,c,d,e,f,g,h}{a,b,c,d,e,f,g,h}{a,b}";
        assert_eq!(expand_braces(many).len(), 32);
    }

    #[test]
    fn full_brace_expansion_has_no_round_or_count_truncation() {
        let many = "{a,b,c,d,e,f,g,h}{a,b,c,d,e,f,g,h}{a,b}";
        assert_eq!(expand_braces_fully(many).map(|r| r.len()), Some(128));
        // a fifth group Python leaves as text
        let five = "~/{a,b}/{a,b}/{a,b}/{a,b}/../../../../{.config,x}/chromium";
        assert!(expand_braces(five).iter().all(|r| r.contains('{')));
        let full = expand_braces_fully(five).unwrap();
        assert_eq!(full.len(), 32);
        assert!(full.contains(&"~/a/a/a/a/../../../../.config/chromium".to_string()));
        assert_eq!(expand_braces_fully("a/b"), Some(vec!["a/b".to_string()]));
        // past the caps: too large to check
        assert_eq!(expand_braces_fully(&"{a,b}".repeat(13)), None);
        assert!(expand_braces_fully(&"{a,b}".repeat(12)).is_some());
        let wide = format!("{{{}}}", vec!["x"; BRACE_MAX_RESULTS + 1].join(","));
        assert_eq!(expand_braces_fully(&wide), None);
        let long = format!("{}{{a,b}}", "x".repeat(BRACE_MAX_BYTES / 2));
        assert_eq!(expand_braces_fully(&long), None);
    }

    #[test]
    fn walkers_follow_keys_and_stop_at_depth() {
        let v = anthology_pycompat::json::loads(
            r#"{"file_path": "a", "content": "b", "nested": {"Dir": ["c", {"x": "d"}]}, "code": "e"}"#,
        )
        .unwrap();
        for depth in [Some(MAX_WALK_DEPTH), None] {
            let mut out = Vec::new();
            path_strings(&v, &["content"], depth, &mut out);
            assert_eq!(out, ["a", "c", "d"]);
            let mut out = Vec::new();
            code_strings(&v, depth, &mut out);
            assert_eq!(out, ["e"]);
        }
        let mut deep = anthology_pycompat::json::Value::Str("~/.config/chromium".into());
        for _ in 0..20 {
            deep = anthology_pycompat::json::Value::Array(vec![deep]);
        }
        let mut map = anthology_pycompat::json::Map::new();
        map.insert("path".into(), deep);
        let deep = Value::Object(map);
        let mut out = Vec::new();
        path_strings(&deep, &[], Some(MAX_WALK_DEPTH), &mut out);
        assert!(out.is_empty());
        // strict: the whole input is read, at any depth
        path_strings(&deep, &[], None, &mut out);
        assert_eq!(out, ["~/.config/chromium"]);
    }

    #[test]
    fn the_code_candidates_of_a_text_are_scanned_once_for_every_rule() {
        let limits = Limits::default();
        let paths = Paths::new("/home/tester", &limits, true);
        let code = ["x = 'a/b'\nopen('~/.config/chromium/x')".to_string()];
        let other = ["y = 'c/d'".to_string()];
        assert_eq!(paths.code_hits_profile(&code, None, true), Ok(true));
        assert_eq!(paths.code_hits_key(&code, None, true), Ok(false));
        assert_eq!(
            paths.candidate_scans.get(),
            1,
            "G3 then G7 on the same code"
        );
        // other code is scanned afresh: a cached answer is never read for different code
        assert_eq!(paths.code_hits_key(&other, None, true), Ok(false));
        assert_eq!(paths.candidate_scans.get(), 2);
    }

    #[test]
    fn code_that_cannot_name_the_key_folder_is_not_read_word_by_word() {
        let limits = Limits::default();
        let paths = Paths::new("/home/tester", &limits, true);
        let hit = |code: &str| paths.code_hits_key(&[code.to_string()], None, true);
        assert_eq!(hit("x = 'a/b'\ny = 'c/d'"), Ok(false));
        assert!(!text_may_name_key("x = 'a/b'\ny = 'c/d'"));
        // the name, in any case, a glob, a brace group, `$` and `~` each keep the words read
        for code in [
            "open('~/.config/anthology-helper/k')",
            "open('~/.config/ANTHOLOGY-Helper/k')",
            "open('~/.config/anthology-hel*/k')",
            "open('~/.config/{anthology-,x}helper/k')",
            "open('$HOME/.config/anthology-helper/k')",
        ] {
            assert!(text_may_name_key(code), "{code}");
            assert_eq!(hit(code), Ok(true), "{code}");
        }
        for c in KEY_SPLICE {
            assert!(text_may_name_key(&format!("open('a/{c}b')")), "{c}");
        }
        assert!(!text_may_name_key("open('a/anthology-helpe/b')"));
    }

    #[test]
    fn the_early_skip_cannot_hide_a_key_path_behind_an_at_a_glued_option_or_commas() {
        let limits = Limits::default();
        let paths = Paths::new("/home/tester", &limits, true);
        let hit = |code: &str| paths.code_hits_key(&[code.to_string()], None, true);
        // every piece of a word is a part of it, so the word and its text still pass the skip
        for code in [
            "run('@/home/tester/.config/anthology-helper/k')",
            "run('f=@~/.config/anthology-helper/k')",
            "run('-f$HOME/.config/anthology-helper/k')",
            "run('-f~/.config/anthology-helper/k')",
            "run('-d@/home/tester/.config/anthology-helper/k')",
            "run('type=bind,source=/home/tester/.config/anthology-helper,target=/k')",
            "run('type=bind,source=~/.config/{anthology-,x}helper,target=/k')",
            "run('a,/home/tester/.config/ANTHOLOGY-HELPER/k')",
        ] {
            assert!(text_may_name_key(code), "{code}");
            assert_eq!(hit(code), Ok(true), "{code}");
        }
        for code in [
            "run('@a/b', 'f=@c/d', '-fe/g', 'type=bind,source=/x,target=/k')",
            "run('@/home/tester/.config/anthology/k')",
        ] {
            assert_eq!(hit(code), Ok(false), "{code}");
        }
    }

    #[test]
    fn escaped_spaces_match_the_python_pattern() {
        assert_eq!(unescape_spaces("a\\ b"), "a b");
        assert_eq!(unescape_spaces("a\\\\\\ b"), "a b");
        assert_eq!(unescape_spaces("a\\b\\\\ c"), "a\\b c");
        assert_eq!(unescape_spaces("\\\\"), "\\\\");
        assert_eq!(unescape_spaces("x\\"), "x\\");
        assert_eq!(unescape_spaces("\\ \\ "), "  ");
        assert_eq!(unescape_spaces("\u{e9}\\ \u{fc}"), "\u{e9} \u{fc}");
    }

    #[test]
    fn home_dirs() {
        let home = vec!["home".to_string(), "tester".to_string()];
        assert!(is_home_dir(&["home", "tester"], &home));
        assert!(is_home_dir(&["users", "x"], &[]));
        assert!(is_home_dir(&["root"], &[]));
        assert!(!is_home_dir(&["opt"], &home));
        assert!(!is_home_dir(&[], &[]));
    }
}
