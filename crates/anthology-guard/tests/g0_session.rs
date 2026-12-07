//! G0 session audit: commands a long agent session had blocked as "too complex" (G0), or as a Chrome
//! profile (G3) where the text was a regex. Replayed against the guard:
//! 1. Inline code written in quotes (`node -e "..."`, `python3 -c "..."`, a heredoc fed to `python3 -`) holds
//!    many `{a,b}` groups (objects, blocks, format strings) and a `/` or `*` in them. The text read each group as
//!    a brace expansion, and a script with enough groups was "too large to expand", so G0. Bash expands no group
//!    in a quoted word, and an interpreter reads the word as code: such a word, and the code the interpreter is
//!    given, no longer makes the check too large to read. A shell word of any other program, and an unquoted
//!    group, still do.
//! 2. A regex that strips C comments (`r'/\*.*?\*/'`) read as the path `/*.*?/*`, which can match a profile
//!    folder, once `cd` gave it a base. A backslash before `*` or `?` is an escape, not a separator.
//! 3. The shapes that stay blocked say what to change: a `case` arm that starts with a glob, a `[ ... ]` test
//!    with a substitution in a quoted script, a file the command writes and then runs, an unquoted `(` beside a
//!    glob, and a `read` beside a word shaped like a subscript.

#[path = "support/gd.rs"]
mod gd;

use anthology_guard::{
    CASE_ARM_HINT, GLOB_PAREN_HINT, HookResult, PROGRAM_HINT, READ_VALUE_HINT, Rule, SOURCE_HINT,
    SUBSCRIPT_HINT, TEST_BRACKET_HINT, TOO_COMPLEX, Verdict, WRITTEN_SCRIPT_HINT, check, decide,
};
use anthology_pycompat::json::{self, Map, PY_DEFAULT, Value};
use anthology_shell::READ_VALUE_STOP;

use gd::{HOME, bash, obj};

const G0: &str = "Blocked by anthology-guardrails (G0): ";

fn verdict(command: &str) -> Verdict {
    let (tool, input) = bash(command);
    check(&tool, &input, HOME)
}

fn hook(command: &str) -> HookResult {
    let mut m = Map::new();
    m.insert("tool_name".into(), Value::Str("Bash".into()));
    m.insert(
        "tool_input".into(),
        obj(&[("command", Value::Str(command.into()))]),
    );
    decide(
        json::dumps(&Value::Object(m), &PY_DEFAULT).as_bytes(),
        HOME,
        false,
    )
}

#[track_caller]
fn assert_all(commands: &[String], want: Verdict) {
    let wrong: Vec<String> = commands
        .iter()
        .filter_map(|c| {
            let got = verdict(c);
            (got != want).then(|| format!("{:?}: {got:?}", &c[..c.len().min(120)]))
        })
        .collect();
    assert!(wrong.is_empty(), "want {want:?}:\n{}", wrong.join("\n"));
}

/// Object literals with a comma in each group, a `/` in one, and a `*` in every value: a word of this much is
/// more than a brace expansion can list (the groups multiply, and no group may be set aside).
fn script() -> String {
    let mut js = String::from("const half = (x) => { return x / 2, x * 2 };\n");
    for k in 0..14 {
        js.push_str(&format!("const o{k} = {{a: {k} * 2, b: {k} * 3}};\n"));
    }
    js.push_str("console.log(half(o1.a));");
    js
}

#[test]
fn a_long_quoted_script_is_not_a_brace_expansion_too_large_to_check() {
    let js = script();
    let py = js.replace("const ", "").replace(';', "");
    let mut commands = vec![
        format!("node -e \"{js}\""),
        format!("node -e '{js}'"),
        format!("cd /home/tester/proj && node -e \"{js}\""),
        format!("docker run --rm node:24 node -e \"{js}\""),
        format!("docker run --rm -v \"$PWD\":/w -w /w node:24 node -e \"{js}\" arg"),
        format!("python3 -I -c \"{py}\""),
        format!("ruby -e '{js}'"),
        // text fed to an interpreter's stdin is code too
        format!("python3 - <<'EOF'\n{js}\nEOF"),
        format!("cd /home/tester/proj && python3 -I - <<'EOF'\n{py}\nEOF"),
    ];
    commands.push("echo ready | node -".to_string());
    assert_all(&commands, Verdict::Allow);
}

#[test]
fn an_unquoted_group_and_the_words_of_another_program_still_cap() {
    let slashed = "{a/b,c*}".repeat(14);
    // the shell expands an unquoted group: too large to check, whoever reads the word
    assert_all(
        &[
            format!("ls ~/{slashed}/x"),
            format!("node x.js ~/{slashed}/x"),
            format!("python3 -c 'print(1)' ~/{slashed}/x"),
            format!("docker run --rm img node -e 'x' ~/{slashed}/x"),
            // a quoted word of a program that is not an interpreter: its text may reach an expansion later
            format!("echo '~/{slashed}/x'"),
            format!("ls \"{slashed}\""),
        ],
        Verdict::TooComplex,
    );
}

#[test]
fn a_quoted_script_that_names_a_profile_is_still_refused() {
    let js = script();
    let profile = "/home/tester/.config/google-chrome/Default/Cookies";
    let key = "/home/tester/.config/anthology-helper/k.env";
    assert_all(
        &[
            format!("node -e \"{js}\nrequire('fs').readFileSync('{profile}')\""),
            format!("python3 -I -c \"open('{profile}')\n{js}\""),
            format!("python3 - <<'EOF'\n{js}\nopen('{profile}')\nEOF"),
            "node -e \"{a,b}\" ~/.config/google-chrome".to_string(),
        ],
        Verdict::Block(Rule::G3),
    );
    assert_all(
        &[
            format!("node -e \"{js}\nrequire('fs').readFileSync('{key}')\""),
            format!("python3 - <<'EOF'\n{js}\nopen('{key}')\nEOF"),
        ],
        Verdict::Block(Rule::G7),
    );
    // a group that spells the profile folder inside a quoted script is read as the expansion it may be
    assert_all(
        &[
            "node -e \"require('~/.config/{google-chrome,x}/Default/Cookies')\"".to_string(),
            "python3 -c \"open('~/.config/{chromium,x}/Default')\"".to_string(),
        ],
        Verdict::Block(Rule::G3),
    );
}

#[test]
fn a_regex_is_not_a_profile_path() {
    // `/\*.*?\*/` strips C comments: read with every backslash as a separator it is `/*.*?/*`, the glob of
    // a folder with a dot, then any folder, which matches `.config/google-chrome`
    let regexes = [
        r#"re.sub(r'/\*.*?\*/', '', s, flags=re.S)"#,
        r#"re.sub(r"^/\*.*?\*/", "", s)"#,
        r#"re.sub(r'^\s*/\*.*?\*/', '', s)"#,
        r#"re.sub(r'\s*/\*.*?\*/\s*', '', s)"#,
    ];
    let mut commands: Vec<String> = Vec::new();
    for regex in regexes {
        commands.push(format!("python3 -I -c \"{regex}\""));
        commands.push(format!("cd /home/tester/proj && python3 -I -c \"{regex}\""));
        commands.push(format!("cd /home/tester && python3 -I -c '{regex}'"));
        commands.push(format!(
            "cd /home/tester/proj\npython3 -I - <<'EOF'\n{regex}\nEOF"
        ));
    }
    commands.push("cd /home/tester/proj && grep -E '/\\*.*?\\*/' a.css".to_string());
    commands.push("cd /home/tester/proj && ls '/\\*.*?\\*/'".to_string());
    assert_all(&commands, Verdict::Allow);
}

#[test]
fn a_profile_path_with_an_escape_or_a_glob_is_still_refused() {
    assert_all(
        &[
            "cat /home/tester/.config/google-chrome/Default/Cookies".to_string(),
            "cat ~/.config/google-chrome\\*".to_string(),
            "ls '/home/tester/.config/google-chrome\\*'".to_string(),
            "cd /home/tester && ls '.config/google-chrome\\*'".to_string(),
            "python3 -c \"open('~/.config/google-chrome\\*/Default')\"".to_string(),
            // a backslash that is not before a glob character is still a separator
            "python3 -c \"open('/home/tester/.config\\google-chrome\\Default')\"".to_string(),
            "ls '/home/tester/.config\\google-chrome'".to_string(),
            // a glob made of letters names the folder as before
            "ls ~/.config/google-chr*".to_string(),
            "ls /home/tester/.*/google-chrome".to_string(),
            "cd /home/tester/proj && ls ~/.*/google-chrome/*".to_string(),
        ],
        Verdict::Block(Rule::G3),
    );
}

#[test]
fn a_case_arm_that_starts_with_a_glob_names_the_cause() {
    let command = "for f in a b; do case $f in a) echo 1;; *) echo 2;; esac; done";
    let r = hook(command);
    assert_eq!(r.code, 2);
    assert!(r.stderr.starts_with(G0), "{}", r.stderr);
    assert!(r.stderr.contains(TOO_COMPLEX), "{}", r.stderr);
    assert_eq!(r.stderr.matches(CASE_ARM_HINT).count(), 1, "{}", r.stderr);
    // the cause is the arm, so the generic program hint is left out
    assert!(!r.stderr.contains(PROGRAM_HINT), "{}", r.stderr);
    assert_eq!(r.stderr.matches('\n').count(), 1);
    for command in [
        "case \"$x\" in a) echo 1;; b|c) echo 2;; *) echo 3;; esac",
        "case $x in\n  a) echo 1 ;;\n  *) echo 2 ;;\nesac",
        "for f in a b; do case $f in *full*) echo 1;; *mobile*) echo 2;; esac; done",
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert!(r.stderr.contains(CASE_ARM_HINT), "{command}: {}", r.stderr);
    }
    // the rewrite the hint names is allowed, and so is a case with one arm
    assert_all(
        &[
            "for f in a b; do if [ \"$f\" = a ]; then echo 1; elif [ \"$f\" = b ]; then echo 2; else echo 3; fi; done".to_string(),
            "case $x in a) echo 1;; esac".to_string(),
        ],
        Verdict::Allow,
    );
    // a `;;` in quotes is no arm
    assert!(
        !hook("echo ';; *)' ; echo $(( 1 + ))")
            .stderr
            .contains(CASE_ARM_HINT)
    );
}

#[test]
fn a_test_with_a_substitution_in_a_quoted_script_names_the_rewrite() {
    for command in [
        "timeout 60 bash -c 'until [ \"$(grep -c ready app.log)\" -ge 3 ]; do sleep 5; done'",
        "timeout 60 sh -c 'while ! [ -n \"$(cat /tmp/pid)\" ]; do sleep 1; done'",
        "docker exec c sh -c '[ \"$(cat /tmp/x)\" = ok ] && echo up'",
        "bash -c 'if [ -z `cat f` ]; then echo empty; fi'",
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert_eq!(
            r.stderr.matches(SUBSCRIPT_HINT).count(),
            1,
            "{command}: {}",
            r.stderr
        );
        assert_eq!(
            r.stderr.matches(TEST_BRACKET_HINT).count(),
            1,
            "{command}: {}",
            r.stderr
        );
        assert_eq!(r.stderr.matches('\n').count(), 1, "{command}");
    }
    // `test ARGS` is the same test with no bracket, and a loop run directly needs no quoted script
    assert_all(
        &[
            "timeout 60 bash -c 'until test \"$(grep -c ready app.log)\" -ge 3; do sleep 5; done'".to_string(),
            "docker exec c sh -c 'test \"$(cat /tmp/x)\" = ok && echo up'".to_string(),
            "for i in 1 2 3 4 5 6; do [ \"$(grep -c ready app.log)\" -ge 3 ] && break; sleep 5; done".to_string(),
        ],
        Verdict::Allow,
    );
    // a bracket that is not a test gets the subscript hint alone
    let r = hook("unset 'a[`id`]'");
    assert!(r.stderr.contains(SUBSCRIPT_HINT) && !r.stderr.contains(TEST_BRACKET_HINT));
    let r = hook("python3 -c \"for k in ['f(', '\\$(']: print(k)\"");
    assert!(!r.stderr.contains(TEST_BRACKET_HINT), "{}", r.stderr);
}

#[test]
fn a_file_the_command_writes_and_runs_names_the_rewrite() {
    for command in [
        "cat > check.sh <<'EOF'\necho hi\nEOF\nbash check.sh",
        "printf 'echo hi' > run.sh; sh run.sh 1",
        "printf 'echo hi' > run.sh; . run.sh",
        "cat > run.sh <<'EOF'\necho hi\nEOF\nsource run.sh",
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert_eq!(
            r.stderr.matches(WRITTEN_SCRIPT_HINT).count(),
            1,
            "{command}: {}",
            r.stderr
        );
        assert!(!r.stderr.contains(SOURCE_HINT), "{command}: {}", r.stderr);
    }
    // the rewrite the hint names: the script run alone is allowed
    assert_eq!(hook("bash check.sh").code, 0);
    assert_eq!(hook("sh run.sh 1").code, 0);
}

#[test]
fn an_unquoted_paren_names_itself_and_not_a_variable_program() {
    for command in [
        "grep -rn x src/routes/(site)/themes/[id]/+page.svelte",
        "ls src/routes/(site)/track src/routes/(site)",
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert_eq!(
            r.stderr.matches(GLOB_PAREN_HINT).count(),
            1,
            "{command}: {}",
            r.stderr
        );
        assert!(!r.stderr.contains(PROGRAM_HINT), "{command}: {}", r.stderr);
    }
    assert_all(
        &["grep -rn x 'src/routes/(site)/themes/[id]/+page.svelte'".to_string()],
        Verdict::Allow,
    );
    // a program that really comes from a variable keeps its hint
    let r = hook("V=./run.sh; $V a b");
    assert!(r.stderr.contains(PROGRAM_HINT), "{}", r.stderr);
}

#[test]
fn a_read_beside_a_word_shaped_like_a_subscript_names_the_cause() {
    for command in [
        "while read -r f; do echo \"a[x]\"; done",
        "printf 'a\\nb\\n' | while read -r f; do perl -0pi -e \"s/with(\\s+\\w[\\w-]*\\s*:)/x/g\" \"$f\"; done",
        "read -r line; echo \"a[x]\"",
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert!(
            r.stderr
                .contains(&format!(". Stopped at {READ_VALUE_STOP}{READ_VALUE_HINT}")),
            "{command}: {}",
            r.stderr
        );
        assert_eq!(r.stderr.matches('\n').count(), 1, "{command}");
    }
    // the rewrites the hint names are allowed: the loop and the bracket text in different calls, or the
    // bracket text as an argument of a data program
    assert_all(
        &[
            "while read -r f; do echo \"$f\"; done < list".to_string(),
            "echo \"a[x]\"".to_string(),
            "while read -r f; do grep \"a[x]\" \"$f\"; done < list".to_string(),
            "perl -0pi -e 's/with(\\s+\\w[\\w-]*\\s*:)/x/g' a.txt".to_string(),
        ],
        Verdict::Allow,
    );
}
