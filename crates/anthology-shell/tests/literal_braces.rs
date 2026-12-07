//! `Entry::literal_braces`: for each word of an entry, whether bash can brace-expand it. A group inside quotes
//! or after a backslash is text, so a word written that way has the flag; a word with an unquoted `{`, `}` or `,`
//! does not. The flag is additive (the guard reads it): the replayed shell goldens do not carry it.
//!
//! `READ_VALUE_STOP`: a command that reads input and also holds a word shaped like a subscript names the stop.

use anthology_shell::{READ_VALUE_STOP, UNSEEN_VALUE_STOP, analyze};

const HOME: &str = "/home/tester";

fn flags(command: &str) -> Vec<bool> {
    let a = analyze(command, HOME);
    let entry = a.entries.last().expect("an entry");
    assert_eq!(entry.literal_braces.len(), entry.raw.len(), "{command}");
    entry.literal_braces.clone()
}

#[test]
fn a_quoted_group_is_literal_and_an_unquoted_one_is_not() {
    assert_eq!(
        flags(r#"node -e "const f = () => { return a / 2, b }" x"#),
        [true, true, true, true]
    );
    assert_eq!(
        flags("node -e 'const o = {a: 1, b: 2}' x"),
        [true, true, true, true]
    );
    // an unquoted group, or a comma, is not
    assert_eq!(flags("ls {a,b} c"), [true, false, true]);
    assert_eq!(flags("ls a,b c"), [true, false, true]);
    assert_eq!(flags(r#"ls "x"{a,b}"#), [true, false]);
    // escaped braces expand nothing, but the unquoted comma still counts: the flag is conservative
    assert_eq!(flags(r#"ls x\{a,b\}"#), [true, false]);
    // a quoted group beside an unquoted one in the same word is too complex (the analysis stops)
    assert!(analyze(r#"ls "{a,b}"{c,d}"#, HOME).incomplete);
}

#[test]
fn a_word_the_lexer_has_no_flag_for_is_not_literal() {
    // the lenient reading (an unbalanced quote) knows nothing of the quoting: no flag
    let a = analyze("node -e \"{a,b}", HOME);
    for entry in &a.entries {
        assert!(entry.literal_braces.iter().all(|f| !f), "{entry:?}");
    }
}

#[test]
fn a_read_beside_a_subscript_shape_names_its_stop() {
    for command in [
        "while read -r f; do echo \"a[x]\"; done",
        "read -r f; echo 'a[x]'",
        "while read -r f; do perl -pi -e \"s/(\\w[\\w-]*)/x/\" \"$f\"; done",
    ] {
        let a = analyze(command, HOME);
        assert!(a.incomplete, "{command}");
        assert_eq!(a.named_stop.as_deref(), Some(READ_VALUE_STOP), "{command}");
    }
    // a substitution and no read keeps the older name; a read and a substitution together stay unnamed
    let a = analyze("x=$(date); (( x ))", HOME);
    assert_eq!(a.named_stop.as_deref(), Some(UNSEEN_VALUE_STOP));
    let a = analyze("read -r f; echo \"a[x]\" $(date)", HOME);
    assert!(a.incomplete);
    assert_eq!(a.named_stop, None);
    // no subscript shape: complete
    assert!(!analyze("while read -r f; do echo \"$f\"; done", HOME).incomplete);
}
