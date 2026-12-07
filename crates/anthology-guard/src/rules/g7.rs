//! G7: the helper key folder, `~/.config/anthology-helper/` (Rust-only: the shipped Python
//! guard has no such rule). Same shape as G3, over [`crate::data::KEY_ROOTS`]: a path among a
//! tool's path-like inputs, a shell entry's words and redirection targets, or spelled inside code.

use anthology_pycompat::json::Value;
use anthology_shell::Entry;

use super::g3::PLAIN_TEXT_KEYS;
use super::{Limit, either, entry_words};
use crate::paths::{Paths, code_strings, path_strings, search_roots};

/// The G7 test on a tool's input: strings under path-like keys, the Glob/Grep search roots,
/// and code under code keys. Grep's `pattern` is a regex over file contents, not a path;
/// Glob's is a path glob.
pub(crate) fn g7_input(tool_name: &str, input: &Value, paths: &Paths<'_>) -> Result<bool, Limit> {
    let grep = tool_name == "Grep";
    let mut skip: Vec<&str> = PLAIN_TEXT_KEYS.to_vec();
    if grep {
        skip.push("pattern");
    }
    let mut words: Vec<String> = Vec::new();
    let mut found = Vec::new();
    path_strings(input, &skip, paths.walk_depth(), &mut found);
    words.extend(found.iter().map(|s| (*s).to_string()));
    let keys: &[&str] = if grep {
        &["glob"]
    } else {
        &["pattern", "glob"]
    };
    words.extend(search_roots(input, keys));
    either(
        paths.words_hit(&words, None, |p, c, cwd| p.is_key_path(c, cwd)),
        || {
            let mut code = Vec::new();
            code_strings(input, paths.walk_depth(), &mut code);
            // a script in a tool input is code, not a shell word: no G0 for a brace group too
            // large to expand
            paths.code_hits_key(&code, None, false)
        },
    )
}

/// A key-folder path among the entry's words or redirection targets, or spelled inside the
/// code the entry runs.
pub(crate) fn g7(entry: &Entry, paths: &Paths<'_>) -> Result<bool, Limit> {
    let (words, code_words) = entry_words(entry);
    let cwd = entry.cwd.as_deref();
    let predicate = |p: &Paths<'_>, c: &str, cwd: Option<&str>| p.is_key_path(c, cwd);
    either(
        either(paths.words_hit(&words, cwd, predicate), || {
            paths.code_words_hit(&code_words, cwd, predicate)
        }),
        // inline code is not a shell word: no G0 for a brace group too large to expand
        || paths.code_hits_key(&entry.code, cwd, false),
    )
}
