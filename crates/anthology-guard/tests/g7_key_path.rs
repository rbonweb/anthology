//! G7: the helper key folder, `~/.config/anthology-helper/`. The guard refuses any read of it,
//! whichever tool names it and whichever way the path is spelled. Only that exact folder and
//! what is under it: `~/.config/anthology/` (other Anthology credentials) and a folder that only
//! shares the prefix stay readable.

#[path = "support/gd.rs"]
mod gd;

use anthology_guard::{Rule, Verdict, check, check_with};
use anthology_pycompat::json::Value;
use anthology_shell::Limits;

use gd::{HOME, bash, obj};

fn tool(name: &str, entries: &[(&str, &str)]) -> (Value, Value) {
    let entries: Vec<(&str, Value)> = entries
        .iter()
        .map(|(k, v)| (*k, Value::Str((*v).into())))
        .collect();
    (Value::Str(name.into()), obj(&entries))
}

fn verdict(call: (Value, Value)) -> Verdict {
    check(&call.0, &call.1, HOME)
}

fn assert_g7(call: (Value, Value), what: &str) {
    assert_eq!(verdict(call), Verdict::Block(Rule::G7), "{what}");
}

fn assert_allowed(command: &str) {
    assert_eq!(verdict(bash(command)), Verdict::Allow, "{command}");
}

#[test]
fn the_message_names_the_folder_and_the_reason() {
    assert_eq!(Rule::G7.id(), "G7");
    assert_eq!(
        Rule::G7.message(),
        "the helper key folder ~/.config/anthology-helper is off-limits; anthology helper reads it itself"
    );
    assert_eq!(Rule::ALL.len(), 7);
    assert_eq!(Rule::ALL[6], Rule::G7);
}

#[test]
fn a_file_tool_path_into_the_key_folder_is_refused() {
    for path in [
        "~/.config/anthology-helper/opencode.env",
        "/home/tester/.config/anthology-helper/x.env",
        "$HOME/.config/anthology-helper/x.env",
        "/home/tester/.config/anthology-helper",
        "/home/tester/.config/anthology-helper/",
        "/home/tester/.config/./anthology-helper/x.env",
        "/home/tester/.config/other/../anthology-helper/x.env",
        "/home/tester/.config/Anthology-Helper/x.env",
    ] {
        assert_g7(tool("Read", &[("file_path", path)]), path);
    }
}

#[test]
fn a_shell_word_into_the_key_folder_is_refused() {
    for command in [
        "cat ~/.config/anthology-helper/opencode.env",
        "cp $HOME/.config/anthology-helper/a.env /tmp/x",
        "ls ~/.config/anthology-helper",
        "cd ~/.config && cat anthology-helper/k.env",
        "cd ~/.config/anthology-helper && cat k.env",
        "cat ~/.config/{anthology-helper,x}/k.env",
        "cat ~/.config/anthology-*/k.env",
        "cat < ~/.config/anthology-helper/k.env",
    ] {
        assert_g7(bash(command), command);
    }
}

#[test]
fn a_search_tool_into_the_key_folder_is_refused() {
    assert_g7(
        tool("Glob", &[("pattern", "~/.config/anthology-helper/*")]),
        "Glob pattern",
    );
    assert_g7(
        tool(
            "Grep",
            &[
                ("pattern", "KEY"),
                ("path", "/home/tester/.config/anthology-helper"),
            ],
        ),
        "Grep path",
    );
    assert_g7(
        tool(
            "Glob",
            &[
                ("path", "/home/tester/.config"),
                ("pattern", "anthology-helper/*.env"),
            ],
        ),
        "Glob path and pattern",
    );
}

#[test]
fn code_that_spells_the_key_folder_is_refused() {
    assert_g7(
        bash("python3 -c \"print(open('/home/tester/.config/anthology-helper/k.env').read())\""),
        "python -c",
    );
    assert_g7(
        tool(
            "mcp__repl__run",
            &[(
                "code",
                "open('/home/tester/.config/anthology-helper/k.env').read()",
            )],
        ),
        "code key of a tool input",
    );
}

#[test]
fn code_that_splits_the_folder_name_with_braces_is_refused() {
    // a shell or glob library expands the group at run time: G3 reads the Chrome analog the same way
    assert_g7(
        tool(
            "mcp__repl__run",
            &[(
                "code",
                "open(\"/home/tester/.config/{anthology-,x}helper/k\")",
            )],
        ),
        "brace-split name in a code key",
    );
    // a brace group that cannot name the folder stays allowed
    assert_eq!(
        verdict(tool(
            "mcp__repl__run",
            &[("code", "open(\"/home/tester/.cache/{a,b}/k\")")]
        )),
        Verdict::Allow
    );
}

#[test]
fn code_reads_a_relative_path_anywhere_but_a_word_does_not() {
    // code builds paths from any base, so a nested relative one counts (as G3 reads code)
    assert_g7(
        tool(
            "mcp__repl__run",
            &[("code", "open('proj/.config/anthology-helper/k')")],
        ),
        "relative path in a code key",
    );
    // a path word resolves against the working folder, not the home
    assert_eq!(
        verdict(tool(
            "Read",
            &[("file_path", "proj/.config/anthology-helper/k")]
        )),
        Verdict::Allow
    );
}

#[test]
fn written_text_that_names_the_folder_stays_allowed() {
    // builders write code and docs that name the folder; only a path read is refused
    assert_eq!(
        verdict(tool(
            "Write",
            &[
                ("file_path", "docs/helper.md"),
                (
                    "content",
                    "the key is in ~/.config/anthology-helper/opencode.env"
                ),
            ]
        )),
        Verdict::Allow
    );
    assert_eq!(
        verdict(tool(
            "Edit",
            &[
                ("file_path", "docs/helper.md"),
                ("old_string", "old"),
                (
                    "new_string",
                    "see /home/tester/.config/anthology-helper/x.env"
                ),
            ]
        )),
        Verdict::Allow
    );
    // a Grep pattern is a regex over file contents, not a path
    assert_eq!(
        verdict(tool(
            "Grep",
            &[("pattern", "~/.config/anthology-helper"), ("path", "docs")]
        )),
        Verdict::Allow
    );
}

#[test]
fn other_anthology_credentials_and_look_alike_folders_stay_readable() {
    assert_allowed("cat ~/.config/anthology/x.env");
    assert_allowed("ls ~/.config/anthology");
    assert_allowed("echo anthology");
    // the boundary: only the exact folder and what is under it
    assert_allowed("cat ~/.config/anthology-helperx/x");
    assert_allowed("cat ~/.config/anthology-helperx/anthology-helper/x");
    assert_allowed("cat ~/.config/xanthology-helper/x");
    assert_eq!(
        verdict(tool("Read", &[("file_path", "~/.config/anthology/x.env")])),
        Verdict::Allow
    );
}

#[test]
fn the_chrome_rule_still_comes_first() {
    assert_eq!(
        verdict(bash("cat ~/.config/chromium/x")),
        Verdict::Block(Rule::G3)
    );
}

#[test]
fn a_backtrack_limit_never_allows_the_key_folder() {
    let low = Limits { backtrack_limit: 0 };
    let (name, input) = bash("cat /home/tester/.config/anthology-helper/k.env");
    assert_eq!(check_with(&name, &input, HOME, &low), Verdict::Incomplete);
    let (name, input) = tool("Read", &[("file_path", "~/.config/anthology-helper/k.env")]);
    assert_eq!(check_with(&name, &input, HOME, &low), Verdict::Incomplete);
}
