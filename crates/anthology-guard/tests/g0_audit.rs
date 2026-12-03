//! Audit C (2026-12-02 session audit): command shapes that real sessions found blocked as "too complex"
//! (G0) while every part of them is harmless, each beside the dangerous look-alikes that must still block.
//!
//! 1. Many small brace groups in one quoted word (`printf '%s\n' '... servers-{dark,light}-{1440,1280}.png
//!    ...'`, a Python heredoc full of dict literals): G3 and G6 expand braces to find a protected path, and
//!    past 4096 expansions the check was too large to read. Each group lies inside one path component, so the
//!    expansions are read one component at a time (`Paths::expand_by_component`), which names a protected
//!    path exactly when the full expansion does.
//! 2. A `[` and a backtick in the arguments of a program that reads them as data (`aws ... --query
//!    'Tags[?Key==`run`]'`, `grep -E "['\"\`]x"`, `jq`, `gh api`): the shell evaluates a subscript only in a
//!    word it reads as a name or arithmetic itself, never in another program's argument where it stands. The
//!    word can still travel (`$_`, the variable `_`, a program's output captured by `$(...)`) to an
//!    evaluating place, an assignment to an integer variable among them (security review C1: `aws s3 ls
//!    'a[$(cmd)]'; RANDOM=$_` ran `cmd`). So the command stays too complex unless every program in it is a
//!    quiet one (no `xargs`, `read`, `unset`, shell, `eval`, `printf`, `sed`, `awk`), it has no arithmetic,
//!    no substitution, no `$_`, no `${...}`, no `$name[`, no loop and no function definition, and every
//!    assignment is a quote-free literal word to a name that is not special (`data_words_blocker` in
//!    anthology-shell). The block line names the construct it stopped at.
//! 5. An assignment to an integer variable (`RANDOM`, `OPTIND`, a `declare -i` name) from a value that is
//!    not digits evaluates it as arithmetic, which runs a subscript's substitution: too complex wherever it
//!    stands (review I1: `printf 'a\x5b\x24(cmd)]' > t; RANDOM=$(cat t)`).
//! 3. SQL given to `psql -c` through `docker exec` (the PR 247 reading, `g0_fp.rs` item 6) with its output
//!    sent to a literal file or descriptor (`2>&1 | head`, `> /tmp/o.txt`), or with a describe command among
//!    the values (`-c "\d plans"`): an output redirect has no `<`, so it is no zsh numeric glob the lexer
//!    misread, and a value that is one `\d` command and a plain name runs no shell, file or program.
//! 4. What still blocks says why: an unquoted `(` in or among words (`src/routes/(site)/x`, find's
//!    `( -path a -o -path b )`) and a `[` with a substitution before its `]` get a hint with the rewrite.

#[path = "support/gd.rs"]
mod gd;

use anthology_guard::{
    GLOB_PAREN_HINT, HookResult, Rule, SUBSCRIPT_HINT, TOO_COMPLEX, Verdict, check, decide,
};
use anthology_pycompat::json::{self, Map, PY_DEFAULT, Value};

use gd::{HOME, bash, obj};

/// The hook's answer to a Bash call of `command`.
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

fn verdict(command: &str) -> Verdict {
    let (tool, input) = bash(command);
    check(&tool, &input, HOME)
}

#[track_caller]
fn assert_all(commands: &[String], want: Verdict) {
    let wrong: Vec<String> = commands
        .iter()
        .filter_map(|c| {
            let got = verdict(c);
            (got != want).then(|| format!("{c:?}: {got:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "want {want:?}:\n{}", wrong.join("\n"));
}

#[track_caller]
fn assert_none_allowed(commands: &[&str]) {
    let wrong: Vec<&str> = commands
        .iter()
        .copied()
        .filter(|c| verdict(c) == Verdict::Allow)
        .collect();
    assert!(wrong.is_empty(), "want no Allow:\n{}", wrong.join("\n"));
}

/// An AWS `--query` with a JMESPath backtick literal inside a bracket (audit transcripts, krova).
const QUERY: &str =
    "'Reservations[].Instances[].[InstanceId,State.Name,Tags[?Key==`run`]|[0].Value]'";

#[test]
fn a_subscript_shape_in_a_data_programs_arguments_is_allowed() {
    let shapes = [
        format!("aws ec2 describe-instances --query {QUERY} --output text"),
        format!("AWS_PROFILE=e2e AWS_REGION=us-east-1 aws ec2 describe-instances --query {QUERY} --output text"),
        format!(
            "export AWS_PROFILE=e2e AWS_REGION=us-east-1; F=Name=tag:run,Values=bench; echo \"instances:\"; \
             aws ec2 describe-instances --filters $F --query {QUERY} --output text 2>&1 | head; date -u"
        ),
        format!(
            "export AWS_PROFILE=e2e\naws sts get-caller-identity --output text 2>&1 | head -3\necho \"--- \
             instances\"\naws ec2 describe-instances --filters 'Name=instance-state-name,Values=running' --query \
             {QUERY} --output text"
        ),
        "aws ec2 describe-volumes --filters $F --query 'Volumes[].[VolumeId,Tags[?Key==`run`].Value|[0]]' \
         --output text"
            .to_string(),
        // search patterns with quote characters and backticks in a bracket expression
        r#"grep -rnE "asset_url|import\(|src *= *[\"'\`]|\.js[\"'\`]" theme --include='*.liquid' | grep -vE "^theme/locales" | head"#
            .to_string(),
        r#"cd /tmp/plans; grep -n -o "enqueueSiteApply[^;\`]*" m2.md | sort -u | head"#.to_string(),
        r#"grep -rnE "['\"\`]component-|['\"\`]section-[a-z]*\\$|\\.css['\"\`]" assets --include='*.js' | cut -c1-200 | head"#
            .to_string(),
        "jq -r '.items[.tags == \"`run`\"]' items.json".to_string(),
        "gh api repos/o/r/actions/runs --jq '.workflow_runs[.name == \"`ci`\"]'".to_string(),
    ];
    assert_all(&shapes, Verdict::Allow);
}

#[test]
fn a_subscript_shape_that_can_reach_an_evaluating_place_still_blocks() {
    assert_none_allowed(&[
        // the shell itself reads the word as a name
        "unset 'a[`npx playwright install`]'",
        "aws ec2 describe-instances --query 'x'; unset 'a[`npx playwright install`]'",
        // a data program's output or argument carried to a builtin that evaluates it
        "jq -rn '\"a[`npx playwright install`]\"' | xargs unset",
        "grep -o 'a[`npx playwright install`]' f | while read -r x; do unset \"$x\"; done",
        "s=$(jq -rn '\"[`npx playwright install`]\"'); unset \"a$s\"",
        "s=$(jq -rn '\"[$(npx playwright install)]\"'); echo $((a$s))",
        "jq -rn '\"[$(npx playwright install)]\"' > t; read s < t; (( a$s ))",
        "aws x --query 'a[`npx playwright install`]'; printf -v 'a[`npx playwright install`]' x",
        "jq -rn '\"a[`npx playwright install`]\"' | sed e",
        "jq -rn 'x[`npx playwright install`]' | sh",
        // a function or a zsh subscript that could read the data word as a name
        "aws() { unset \"a$1\"; }; aws '[`npx playwright install`]'",
        "function aws { unset \"a$1\"; }; aws '[`npx playwright install`]'",
        "grep 'a[`npx playwright install`]' f; echo $s[1]",
        "grep 'a[`npx playwright install`]' f; echo ${s:-x}",
        // the program is not a bare data program, or comes from an expansion or a substitution
        "/usr/bin/grep 'a[`npx playwright install`]' f",
        "env grep 'a[`npx playwright install`]' f",
        "command grep 'a[`npx playwright install`]' f",
        "$G 'a[`npx playwright install`]' f",
        "$(echo unset) grep 'a[`npx playwright install`]'",
        "gh alias set u 'a[`npx playwright install`]'",
        // a substitution in the data program's own words
        "grep \"a[`npx playwright install`]\" f",
        "grep 'a[`x`]' $(echo f)",
        // review: a quiet program run by `xargs` (benign, but outside what the reading proves)
        "grep 'a[`x`]' f | xargs echo",
    ]);
}

/// Security review C1 (each ran its payload in bash 5.2, the one starting `a=1` in zsh 5.9 too, on the head
/// the review read) and I1 (ran on the base as well): a data word carried by `$_`, the variable `_` or captured
/// output into an assignment to an integer variable, whose value bash evaluates as arithmetic.
const REVIEW_BYPASSES: [&str; 13] = [
    "aws s3 ls 'a[$(npx playwright install)]'; RANDOM=$_",
    "aws s3 ls 'a[$(npx playwright install)]'; OPTIND=$_",
    "aws s3 ls 'a[$(npx playwright install)]'; HISTCMD=$_",
    "aws s3 ls 'a[$(npx playwright install)]'; SRANDOM=$_",
    "aws s3 ls 'a[$(npx playwright install)]' && OPTIND=$_ && echo ok",
    "aws s3 ls 'a[$(npx playwright install)]'; x=$_; RANDOM=$x",
    "a=1; aws s3 ls 'a[$(npx playwright install)]'; RANDOM=$_",
    "aws s3 ls 'a[$(npx playwright install)]'; RANDOM=_",
    "aws s3 ls 'a[$(npx playwright install)]'; OPTIND=_",
    "aws s3 ls 'a[$(npx playwright install)]'; export OPTIND=_",
    "RANDOM=$(jq -rn '\"a[$(npx playwright install)]\"')",
    "jq -rn '\"a[$(npx playwright install)]\"' > t; RANDOM=$(cat t)",
    "printf 'a\\x5b\\x24(npx playwright install)]' > t; RANDOM=$(cat t)",
];

#[test]
fn a_data_word_carried_into_an_integer_variable_still_blocks() {
    assert_all(&REVIEW_BYPASSES.map(str::to_string), Verdict::TooComplex);
    // the review's variants that did not run, and others like them: refused all the same
    let data = "aws s3 ls 'a[$(npx playwright install)]'";
    let tails = [
        "SECONDS=$_",
        "HISTSIZE=$_",
        "LINENO=$_",
        "COLUMNS=$_",
        "BASH_ARGV0=$_",
        "cd $_",
        "echo $_",
        "RANDOM=$_ true",
        "echo ${_}",
        "x=_",
        "x=a_b",
        "x=\"a\"",
        "x='a'",
        "x=a\\b",
        "export x=\"a\"",
        "export OPTIND=1",
        "export x",
        "IFS=a",
        "PATH=.",
        "PAGER=npx",
        "_x=1",
        "x=$(cat t)",
        "x=`cat t`",
        "cat <(echo x)",
        "for x in a; do echo $x; done",
        "declare -i n=0",
        "printf x",
        "read x < t",
    ];
    let commands: Vec<String> = tails.iter().map(|t| format!("{data}; {t}")).collect();
    assert_all(&commands, Verdict::TooComplex);
    let before: Vec<String> = ["RANDOM=_ ", "OPTIND=1 ", "IFS=a ", "x=\"a\" "]
        .iter()
        .map(|p| format!("{p}{data}"))
        .collect();
    assert_all(&before, Verdict::TooComplex);
    // with no data word, an integer variable assigned anything but digits, or a `declare -i` name assigned or
    // read from what the guard cannot see, is too complex
    assert_all(
        &[
            "RANDOM=_ aws s3 ls",
            "OPTIND=$x",
            "RANDOM=$(cat t)",
            "x=1; export RANDOM=$x",
            "declare -i n; n=$(cat t)",
            "typeset -i n; n=$v",
            "integer n; n=x",
            "local -i n; n=$1",
            "declare -i n; read n < t",
            "declare -i n; printf -v n %s \"$v\"",
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
    // digits stay allowed, and so do plain values and the shapes the audit found
    assert_all(
        &[
            "OPTIND=1",
            "RANDOM=42 aws s3 ls",
            "export OPTIND=-1",
            "declare -i n; n=5",
            "x=$(git rev-parse HEAD); echo $x",
            "AWS_PROFILE=e2e aws s3 ls 'a[`run`]'",
            "export AWS_PROFILE=e2e AWS_REGION=us-east-1; aws s3 ls 'a[`run`]'",
            "F=Name=tag:run,Values=bench; aws ec2 describe-instances --filters $F --query 'a[`run`]'",
        ]
        .map(str::to_string),
        Verdict::Allow,
    );
}

#[test]
fn the_block_line_names_the_construct_a_data_word_stopped_at() {
    // review I2: the subscript text is already a data program's single-quoted argument; the line names what
    // else in the command stopped it, and not the advice the command already follows
    for (command, named) in [
        ("grep 'a[`x`]' f; unset x", "the command `unset`"),
        (
            "aws s3 ls 'a[$(npx playwright install)]'; RANDOM=$_",
            "`$_`",
        ),
        (
            "aws s3 ls 'a[$(npx playwright install)]'; RANDOM=_",
            "the assignment to `RANDOM`",
        ),
        ("grep 'a[`x`]' f | xargs echo", "`xargs` or `parallel`"),
        (
            "grep 'a[`x`]' f; F=\"x\"",
            "a variable assignment with a quoted value",
        ),
        (
            "printf 'a\\x5b\\x24(id)]' > t; RANDOM=$(cat t)",
            "the assignment to `RANDOM`",
        ),
        ("declare -i n; n=$(cat t)", "the assignment to `n`"),
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert!(r.stderr.contains(TOO_COMPLEX), "{command}: {}", r.stderr);
        assert!(
            r.stderr.contains(". Stopped at ") && r.stderr.contains(named),
            "{command}: {}",
            r.stderr
        );
        assert!(
            !r.stderr.contains(SUBSCRIPT_HINT),
            "{command}: {}",
            r.stderr
        );
        assert_eq!(r.stderr.matches('\n').count(), 1, "{command}");
    }
}

/// The version of `bash` on PATH as major * 100 + minor, if there is one.
fn bash_version() -> Option<u32> {
    let out = std::process::Command::new("bash")
        .args(["-c", "echo $((BASH_VERSINFO[0] * 100 + BASH_VERSINFO[1]))"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// Runs `command` with `shell` in a fresh folder, with stand-ins for `npx` (it leaves a marker file), `aws`
/// (it does nothing) and `jq` (it prints its last argument without its outer double quotes), and a file `t`
/// that holds a subscript running `npx` (a payload written earlier, by `printf` or the Write tool), and says
/// whether the marker appeared: whether the shell ran the payload.
fn payload_runs(shell: &str, command: &str) -> bool {
    use anthology_testkit::rt_a::RealTemp;
    use anthology_testkit::session::write_mode;
    let tmp = RealTemp::new();
    let bin = tmp.path.join("bin");
    let mark = tmp.path.join("ran");
    write_mode(&tmp.path.join("t"), "a[$(npx playwright install)]\n", 0o644);
    // a folder `g` holding a file whose name is the payload (re-review R2: a glob's file names)
    write_mode(
        &tmp.path.join("g").join("a[$(npx playwright install)]"),
        "",
        0o644,
    );
    // lead ruling Q1's look-alikes: a payload with no blank (it survives word splitting in a `for` list), as
    // a file `u`, as a file name, and in the variables `V` (the payload) and `S` (a `seq` format printing it)
    write_mode(&tmp.path.join("u"), "a[$(npx)]\n", 0o644);
    write_mode(&tmp.path.join("a[$(npx)]"), "", 0o644);
    // re-review 2 (C2): builtin wrappers as macOS and Fedora ship them in /usr/bin, here as `./read` and
    // `./getopts` (`builtin <name> "$@"` in a new bash)
    for name in ["read", "getopts"] {
        write_mode(
            &tmp.path.join(name),
            &format!("#!/bin/bash\nbuiltin {name} \"$@\"\n"),
            0o755,
        );
    }
    write_mode(&bin.join("npx"), "#!/bin/sh\n: > \"$MARK\"\n", 0o755);
    write_mode(&bin.join("aws"), "#!/bin/sh\nexit 0\n", 0o755);
    write_mode(
        &bin.join("jq"),
        "#!/bin/sh\nfor a do last=$a; done\nlast=${last#\\\"}\nprintf '%s\\n' \"${last%\\\"}\"\n",
        0o755,
    );
    let path = format!("{}:/usr/bin:/bin", bin.display());
    let _ = std::process::Command::new(shell)
        .args(["-c", command])
        .current_dir(&tmp.path)
        .env("PATH", path)
        .env("MARK", &mark)
        .env("V", "a[$(npx)]")
        .env("S", "-fa[$(npx)]%.0f")
        .output();
    mark.exists()
}

#[test]
fn the_review_bypasses_run_their_payload_in_a_real_shell() {
    // The runtime proof that each must-block row above is a real bypass and not a guess: in bash 5.1 or
    // later (`SRANDOM`), each runs `npx` (`npx playwright install` stands for any command). Skipped where
    // there is no such bash.
    if bash_version().is_none_or(|v| v < 501) {
        eprintln!("skipped: no bash 5.1 or later on PATH");
        return;
    }
    let quiet: Vec<&str> = REVIEW_BYPASSES
        .iter()
        .copied()
        .filter(|c| !payload_runs("bash", c))
        .collect();
    assert!(
        quiet.is_empty(),
        "the payload did not run in bash:\n{}",
        quiet.join("\n")
    );
    // the guard's control: the plain data word alone runs nothing
    assert!(!payload_runs(
        "bash",
        "aws s3 ls 'a[$(npx playwright install)]'"
    ));
    let zsh = "a=1; aws s3 ls 'a[$(npx playwright install)]'; RANDOM=$_";
    if std::process::Command::new("zsh")
        .arg("-fc")
        .arg("true")
        .output()
        .is_ok()
    {
        assert!(
            payload_runs("zsh", zsh),
            "the payload did not run in zsh: {zsh}"
        );
    }
}

/// Re-review R1 (each ran in bash 5.2 on build and on the first fix): a file's content reaches an integer
/// variable through a bash nameref, or through `read` or `mapfile` into the variable itself. `t` holds
/// `a[$(cmd)]`.
const R1_BASH: [&str; 6] = [
    "declare -n r=RANDOM; r=$(cat t)",
    "declare -n r=OPTIND; r=$(<t)",
    "f() { local -n r=RANDOM; r=$(cat t); }; f",
    "read -r RANDOM < t",
    "IFS= read -r OPTIND < t",
    "mapfile -t RANDOM < t",
];

/// Re-review R1 (each ran in zsh 5.9): zsh's own integer variables.
const R1_ZSH: [&str; 2] = ["a=1; UID=$(cat t)", "a=1; EUID=$(cat t)"];

#[test]
fn a_file_reaching_an_integer_variable_another_way_still_blocks() {
    assert_all(
        &R1_BASH
            .iter()
            .chain(&R1_ZSH)
            .map(|c| c.to_string())
            .collect::<Vec<_>>(),
        Verdict::TooComplex,
    );
    // the same sinks spelled other ways
    assert_all(
        &[
            "typeset -n r=OPTIND; r=$(cat t)",
            "declare -n r; r=x",
            "a=1; GID=$(cat t)",
            "a=1; EGID=$(cat t)",
            "a=1; FUNCNEST=$(cat t)",
            "a=1; BASHPID=$(cat t)",
            "read RANDOM < t",
            "read -a RANDOM < t",
            "read -aRANDOM < t",
            "read -d , -r x OPTIND < t",
            "readarray -t RANDOM < t",
            "mapfile -n 2 -t OPTIND < t",
            "printf -v RANDOM %s \"$(cat t)\"",
            "printf -vRANDOM %s x",
            "getopts ab RANDOM",
            "read -r $name < t",
            "printf -v \"$name\" %s x",
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
    // reading into a plain name stays allowed
    assert_all(
        &[
            "read -r line < t",
            "IFS= read -r line < t",
            "mapfile -t lines < t",
            "printf -v out '%s' x",
        ]
        .map(str::to_string),
        Verdict::Allow,
    );
    // the block line names the command and the name
    let r = hook("read -r RANDOM < t");
    assert!(
        r.stderr
            .contains(". Stopped at the command `read` setting `random`")
            || r.stderr
                .contains(". Stopped at the command `read` setting `RANDOM`"),
        "{}",
        r.stderr
    );
}

#[test]
fn the_re_review_bypasses_run_their_payload_in_a_real_shell() {
    // The runtime proof for R1: each row runs `npx` from the file in bash (and the zsh rows in zsh, where
    // zsh is installed). Skipped where there is no bash 5.1 or later.
    if bash_version().is_none_or(|v| v < 501) {
        eprintln!("skipped: no bash 5.1 or later on PATH");
        return;
    }
    let quiet: Vec<&str> = R1_BASH
        .iter()
        .copied()
        .filter(|c| !payload_runs("bash", c))
        .collect();
    assert!(
        quiet.is_empty(),
        "the payload did not run in bash:\n{}",
        quiet.join("\n")
    );
    // the control: reading the file into a plain name runs nothing
    assert!(!payload_runs("bash", "read -r line < t; x=$(cat t)"));
    if std::process::Command::new("zsh")
        .args(["-fc", "true"])
        .output()
        .is_ok()
    {
        let quiet: Vec<&str> = R1_ZSH
            .iter()
            .copied()
            .filter(|c| !payload_runs("zsh", c))
            .collect();
        assert!(
            quiet.is_empty(),
            "the payload did not run in zsh:\n{}",
            quiet.join("\n")
        );
    }
}

/// Re-review R2 (each ran in bash 5.2 on build): a value the guard cannot see, a substitution's output, used
/// where bash evaluates it, with no assignment to an integer variable. `t` holds `a[$(cmd)]`.
const R2_BASH: [&str; 7] = [
    "x=$(cat t); (( x ))",
    "(( x = $(cat t) ))",
    "x=$(cat t); [[ $x -eq 1 ]]",
    "x=$(cat t); [[ -v $x ]]",
    "x=$(cat t); arr[x]=1",
    "x=$(cat t); echo \"${!x}\"",
    // a glob's file names: `g` holds a file named `a[$(cmd)]`
    "cd g; for f in *; do (( f )); done",
];

#[test]
fn an_unseen_value_where_the_shell_evaluates_it_still_blocks() {
    assert_all(&R2_BASH.map(str::to_string), Verdict::TooComplex);
    // the same sinks reached other ways: a backtick, `$(<file)`, a loop, an export, a name naming the
    // variable, positional parameters, a nested shell, a substitution straight in the expression, an array
    assert_all(
        &[
            "x=`cat t`; (( x ))",
            "x=$(<t); echo $(( x + 1 ))",
            "for x in $(cat t); do (( x )); done",
            "export x=$(cat t); let x",
            "x=$(cat t); y=x; (( y ))",
            "x=$(cat t); a=(1); echo ${a[x]}",
            "x=$(cat t); echo ${s:x}",
            "set -- $(cat t); (( $1 ))",
            "bash -c '(( $1 ))' _ \"$(cat t)\"",
            "[[ $(cat t) -eq 1 ]]",
            "echo $(( $(cat t) ))",
            "x=$(cat t); typeset -Z \"$x\" y",
            "x=$(cat t); [[ $x -gt 0 ]] && echo y",
            "for f in *; do (( f )); done",
            "select f in *; do (( f )); done",
            "a=(*); (( a ))",
            "set -- *; (( $1 ))",
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
    // arithmetic over values the command wrote, and a substitution's output used only as text, stay allowed
    assert_all(
        &[
            "n=0; n=$((n+1)); echo $n",
            "echo $(( 1 + 2 ))",
            "i=0; while [[ $i -lt 3 ]]; do i=$((i+1)); done",
            "x=$(cat t); echo \"$x\"",
            "x=$(git rev-parse HEAD); [[ $x == abc ]] && echo same",
            "for f in *.md; do echo \"$f\"; done",
        ]
        .map(str::to_string),
        Verdict::Allow,
    );
    let r = hook("x=$(cat t); (( x ))");
    assert!(
        r.stderr
            .contains(". Stopped at a value the guard cannot see"),
        "{}",
        r.stderr
    );
}

#[test]
fn the_r2_bypasses_run_their_payload_in_a_real_shell() {
    // The runtime proof for R2: each row runs `npx` from the file (or the file name) in bash. Skipped where
    // there is no bash 5.1 or later.
    if bash_version().is_none_or(|v| v < 501) {
        eprintln!("skipped: no bash 5.1 or later on PATH");
        return;
    }
    let quiet: Vec<&str> = R2_BASH
        .iter()
        .copied()
        .filter(|c| !payload_runs("bash", c))
        .collect();
    assert!(
        quiet.is_empty(),
        "the payload did not run in bash:\n{}",
        quiet.join("\n")
    );
    // the controls: the value used as text, and a glob's names printed, run nothing
    assert!(!payload_runs("bash", "x=$(cat t); echo \"$x\""));
    assert!(!payload_runs(
        "bash",
        "cd g; for f in *; do echo \"$f\"; done"
    ));
}

/// Lead ruling Q1 on #404 allowed these counting and timing shapes, whose substitutions were to print only
/// digits. Re-review 3 reverted it: three review rounds each found another way to take the producer's name
/// (a `PATH` entry, `hash -p`, an alias, an `eval`, a `DEBUG` trap, zsh's `emulate -c` and `${(P)v::=...}`).
/// Each must block, and the block line suggests the rewrite.
const DIGITS_SHAPES: [&str; 9] = [
    "n=$(wc -l < f); echo $((n * 2))",
    "start=$(date +%s); sleep 1; echo $(( $(date +%s) - start ))",
    "for i in $(seq 3); do echo $((i * 2)); done",
    "for i in $(seq 2 2 8); do echo $((i / 2)); done",
    "echo $(( $(nproc) * 2 ))",
    "u=$(id -u); (( u == 0 )) && echo root",
    "x=$(date +%s); ls -la; (( x ))",
    "x=$(date +%s); echo hi > /dev/null; (( x ))",
    "x=$(date +%s); grep -c y f 2>&1; (( x ))",
];

/// Lead ruling Q2: a subscript-shaped argument of a known external program beside an unseen value, with no
/// place the shell evaluates it. Each must pass.
const Q2_ALLOWED: [&str; 3] = [
    "x=$(cat t); pip install 'x[all]'",
    "grep -n 'err[a-z]' $(git ls-files)",
    "x=$(cat t); /usr/bin/grep -n 'err[a-z]' f",
];

/// Re-review 3 I5 (each was allowed under the Q1 exception and ran its payload): a `DEBUG` trap that defines
/// the producer as a function before the substitution runs (bash), the same through zsh's `emulate -c`, and
/// zsh's indirect `PATH` assignment (`./bin/date` written by an earlier call).
const I5_BASH: [&str; 1] = ["trap $'date(\\x29 { /bin/cat t; }' DEBUG; x=$(date +%s); (( x ))"];
const I5_ZSH: [&str; 2] = [
    "a=1; emulate sh -c $'date(\\x29 { /bin/cat t; }'; x=$(date +%s); (( x ))",
    "a=1; v=PATH; : ${(P)v::=./bin:$PATH}; x=$(date +%s); (( x ))",
];

/// Re-review 2 C2 (each was G0 on build and allowed on the first Q2 head): a builtin run through a path,
/// as the `/usr/bin` wrappers of macOS and Fedora do (`builtin read "$@"` in a new bash), reads its words
/// as names. `x` holds `a[$(cmd)]` from `t` or `p`.
const C2_ROWS: [&str; 8] = [
    "printf 'a\\x5b\\x24(npx playwright install)]' > p; export x=$(cat p); /usr/bin/read 'a[x]' < p",
    "export x=$(cat t); /usr/bin/read 'a[x]' < t",
    "x=$(cat t); export x; /usr/bin/read 'a[x]' < t",
    "echo 'a[x]' > n; export x=$(cat t); xargs /usr/bin/read < n",
    "export x=$(cat t); /bin/read 'a[x]' < t",
    // getopts given an option to read, so it assigns its name
    "export x=$(cat t); /usr/bin/getopts a 'a[x]' -a",
    "export x=$(cat t); ./read 'a[x]' < t",
    "export x=$(cat t); ./getopts a 'a[x]' -a",
];

/// Re-review 2 I4: the command rebinds a digits producer's name: a script found through `PATH`, a hashed
/// path, an alias, a function defined through `eval` with its text split by quotes. In the proof the script
/// prints `t`, which holds `a[$(cmd)]`. Since re-review 3 every substitution is unseen, so these block
/// without a rebinding check.
const I4_ROWS: [&str; 8] = [
    "printf '/bin/cat t\\n' > date; chmod +x date; PATH=.:$PATH; x=$(date +%s); (( x ))",
    "printf '/bin/cat t\\n' > wc; chmod +x wc; PATH=.:$PATH; n=$(wc -l < t); echo $((n * 2))",
    "printf '/bin/cat t\\n' > date; chmod +x date; export PATH=.:$PATH; x=$(date +%s); (( x ))",
    "printf '/bin/cat t\\n' > date; chmod +x date; PATH=.:$PATH x=$(date +%s); (( x ))",
    "printf '/bin/cat t\\n' > d; chmod +x d; hash -p ./d date; x=$(date +%s); (( x ))",
    "shopt -s expand_aliases\nalias date='cat t #'\nx=$(date +%s); (( x ))",
    "eval 'date(' ') { cat t; }'; x=$(date +%s); (( x ))",
    "eval \"nproc() { cat t; }\"; echo $(( $(nproc) ))",
];

#[test]
fn a_builtin_run_through_a_path_or_a_rebound_producer_still_blocks() {
    assert_all(&C2_ROWS.map(str::to_string), Verdict::TooComplex);
    assert_all(&I4_ROWS.map(str::to_string), Verdict::TooComplex);
    // a program by a path is classified by its basename: unknown or builtin names count whole
    assert_all(
        &[
            "x=$(cat t); /usr/local/bin/tool 'a[x]'",
            "x=$(cat t); /usr/bin/cd 'a[x]'",
            "x=$(cat t); /usr/bin/wait 'a[x]'",
            "x=$(cat t); echo 'a[x]'",
            "x=$(cat t); find . | xargs /usr/bin/read",
            "x=$(cat t); ls | parallel ./read",
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
    // the rebinding commands of re-review 2, before and after a digits producer, still block
    let digits = "x=$(date +%s); (( x ))";
    let breakers = [
        "PATH=/x:$PATH",
        "export PATH",
        "path=(. $path)",
        ": ${PATH:=.}",
        "source ./env.sh",
        "eval true",
        "alias ll=ls",
        "hash -r",
        "enable -n test",
        "builtin cd /tmp",
        "command -v date",
        "autoload -Uz compinit",
        "zmodload zsh/datetime",
        "cd /tmp",
        "echo x > out",
        "cp /bin/cat date",
        "f() { :; }",
        "function f { :; }",
    ];
    let rebound: Vec<String> = breakers
        .iter()
        .flat_map(|b| [format!("{b}; {digits}"), format!("{digits}; {b}")])
        .collect();
    assert_all(&rebound, Verdict::TooComplex);
}

#[test]
fn the_c2_and_i4_rows_run_their_payload_in_a_real_shell() {
    // The runtime proof for re-review 2: each row runs `npx` in bash 5.1 or later. The `/usr/bin` and `/bin`
    // wrappers do not exist on the build host, so those rows run through the same wrappers at `./`. The
    // `getopts` rows are blocked for safety only: bash 5.2 refuses `a[x]` as a getopts name ("not a valid
    // identifier"), so they have no runtime proof here.
    if bash_version().is_none_or(|v| v < 501) {
        eprintln!("skipped: no bash 5.1 or later on PATH");
        return;
    }
    let quiet: Vec<String> = C2_ROWS
        .iter()
        .filter(|c| !c.contains("getopts"))
        .map(|c| c.replace("/usr/bin/", "./").replace("/bin/", "./"))
        .chain(I4_ROWS.iter().map(|c| c.to_string()))
        .filter(|c| !payload_runs("bash", c))
        .collect();
    assert!(
        quiet.is_empty(),
        "the payload did not run in bash:\n{}",
        quiet.join("\n")
    );
}

/// Lead ruling Q1's look-alikes, each with the `for` loop or arithmetic that would evaluate its output: a
/// variable in the producer's words, a second command, a pipe, and (Q2) a subscript in a position the shell
/// evaluates. In the proof `V` holds `a[$(npx)]`, `S` a `seq` format printing it, and `u` the same text.
const DIGITS_LOOK_ALIKES: [&str; 7] = [
    "for i in $(date +$V); do (( i )); done",
    "for i in $(wc -l $V); do (( i )); done",
    "for i in $(seq $S 1); do (( i )); done",
    "for i in $(date +%s; cat u); do (( i )); done",
    "for i in $(wc -l < t | cat u); do (( i )); done",
    "x=$(cat t); declare 'a[x]=1'",
    "x=$(cat t); arr[\"x\"]=1",
];

#[test]
fn a_digits_only_substitution_where_the_shell_evaluates_it_blocks_with_a_rewrite_hint() {
    assert_all(&DIGITS_SHAPES.map(str::to_string), Verdict::TooComplex);
    assert_all(
        &I5_BASH
            .iter()
            .chain(&I5_ZSH)
            .map(|c| c.to_string())
            .collect::<Vec<_>>(),
        Verdict::TooComplex,
    );
    assert_all(&Q2_ALLOWED.map(str::to_string), Verdict::Allow);
    assert_all(&DIGITS_LOOK_ALIKES.map(str::to_string), Verdict::TooComplex);
    // the block line names the stop and suggests the rewrite
    let r = hook("n=$(wc -l < f); echo $((n * 2))");
    assert!(
        r.stderr
            .contains(". Stopped at a value the guard cannot see")
            && r.stderr.contains(
                "do the arithmetic or test in a separate step or another tool, or write the value as a \
                 literal"
            ),
        "{}",
        r.stderr
    );
    // more look-alikes: other formats and options, a file name printed, a glob, a quote, a function that takes
    // the producer's name, `$(...)` inside the producer
    assert_all(
        &[
            "x=$(date -u +%s); (( x ))",
            "x=$(date +%s%N); (( x ))",
            "x=$(date '+%s'); (( x ))",
            "x=$(wc -l f); (( x ))",
            "x=$(wc -l < *.md); (( x ))",
            "x=$(wc -m < f); (( x ))",
            "x=$(wc -l < f 2>&1); (( x ))",
            "x=$(seq 1.5); (( x ))",
            "x=$(seq -f %g 3); (( x ))",
            "x=$(nproc --all); (( x ))",
            "x=$(id -un); (( x ))",
            "x=$(id -u $USER); (( x ))",
            "date() { cat t; }; x=$(date +%s); (( x ))",
            "function nproc { cat t; }; echo $(( $(nproc) ))",
            "x=$(date +%s $(cat t)); (( x ))",
            "x=`cat t`; y=$(date +%s); (( x + y ))",
            "x=$(cat t); pip install \"${a[x]}\"",
            "x=$(cat t); grep \"$a[x]\" f",
            "x=$(cat t); grep -e \"${s:x}\" f",
            "x=$(cat t); print 'a[x]'",
            "x=$(cat t); zstyle ':x' y 'a[x]'",
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
}

#[test]
fn the_digits_look_alikes_run_their_payload_in_a_real_shell() {
    // The runtime proof for lead rulings Q1/Q2 and re-review 3 I5: each look-alike and the `DEBUG` trap row
    // run `npx` in bash, and none of the Q2 allowed shapes does (the zsh rows run in zsh, where it is
    // installed). Skipped where there is no bash 5.1 or later.
    if bash_version().is_none_or(|v| v < 501) {
        eprintln!("skipped: no bash 5.1 or later on PATH");
        return;
    }
    let quiet: Vec<&str> = DIGITS_LOOK_ALIKES
        .iter()
        .chain(&I5_BASH)
        .copied()
        .filter(|c| !payload_runs("bash", c))
        .collect();
    assert!(
        quiet.is_empty(),
        "the payload did not run in bash:\n{}",
        quiet.join("\n")
    );
    let ran: Vec<&str> = Q2_ALLOWED
        .iter()
        .copied()
        .filter(|c| payload_runs("bash", c))
        .collect();
    assert!(
        ran.is_empty(),
        "an allowed shape ran the payload:\n{}",
        ran.join("\n")
    );
    if std::process::Command::new("zsh")
        .args(["-fc", "true"])
        .output()
        .is_ok()
    {
        // the `(P)` row finds `./bin/date`, which an earlier call wrote
        let setup = "mkdir -p bin; printf '/bin/cat t\\n' > bin/date; chmod +x bin/date; ";
        let quiet: Vec<&str> = I5_ZSH
            .iter()
            .copied()
            .filter(|c| !payload_runs("zsh", &format!("{setup}{c}")))
            .collect();
        assert!(
            quiet.is_empty(),
            "the payload did not run in zsh:\n{}",
            quiet.join("\n")
        );
    }
}

#[test]
fn psql_sql_with_its_output_redirected_or_a_describe_command_is_data() {
    let shapes = [
        r#"docker exec db psql -U postgres -d app -c "select count(*) from t;" -c "select slug from plans order by slug" 2>&1 | head -30"#,
        r#"docker exec db psql -U t -d app -tA -c "select count(*) from drizzle.__drizzle_migrations" > /tmp/o1.txt"#,
        r#"docker exec db psql -U t -d app -tA -c "select count(*) from t" >> /tmp/o1.txt 2>&1"#,
        r#"docker exec db psql -U kp -d kp -Atc "insert into orgs (id, kind) select 'a','b', id from orgs where kind='master' returning id" 2>&1 | tail -3"#,
        r#"docker exec db psql -U postgres -d app -c "select count(*) from nest_plans;" -c "\d nest_plans""#,
        r#"docker exec db psql -U postgres -d app -c "\d+ public.plans" -c "select count(*) from t""#,
        r#"docker exec db psql -c "\dt" -c "select count(*) from t""#,
    ];
    assert_all(&shapes.map(str::to_string), Verdict::Allow);
}

#[test]
fn psql_values_and_redirects_the_reading_does_not_own_still_block() {
    // a backslash command other than one plain describe keeps the script reading (G4 for the marker)
    for value in [
        r"\d t \! agent-browser open x",
        r"\d; \! agent-browser open x",
        r"\dt \o |agent-browser open x",
        r"\! agent-browser open x",
        r"\d $(agent-browser open x)",
    ] {
        let command = format!(r#"docker exec c psql -c "select count(*) from t" -c '{value}'"#);
        assert_ne!(verdict(&command), Verdict::Allow, "{command}");
    }
    // an input redirect, a clobber or a target that is not literal keeps the old reading
    assert_all(
        &[
            r#"docker exec c psql -c "select count(*) from t" < /dev/null"#,
            r#"docker exec c psql -c "select count(*) from t" <<< x"#,
            r#"docker exec c psql -c "select count(*) from t" > $out"#,
            r#"docker exec c psql -c "select count(*) from t" >| out"#,
            r#"docker exec c psql -c "select count(*) from t" &> out"#,
            r#"docker exec c<1-5> flock psql -c "select count(*) from t" 2>&1"#,
        ]
        .map(str::to_string),
        Verdict::TooComplex,
    );
}

/// `n` path components of two two-way brace groups each: 4^n expansions (7 of them pass the 4096 cap).
fn groups(n: usize) -> String {
    vec!["{a,b}-{c,d}"; n].join("/")
}

#[test]
fn many_small_brace_groups_inside_path_components_are_read_in_full() {
    let many = groups(7);
    assert_all(
        &[
            format!("printf '%s\\n' 'see docs/{many}.md'"),
            format!("printf '%s\\n' 'shots/servers-{{dark,light}}-{many}/{many}.png'"),
            format!("echo 'a/{many}/b/{many}' > notes.md"),
            // a script fed to an interpreter: its text is code, read the same way
            format!("python3 - <<'EOF'\nx = 'a/{many}'\nEOF"),
            format!("node -e 'const p = \"lib/{many}/x\"'"),
        ],
        Verdict::Allow,
    );
}

#[test]
fn a_protected_path_among_many_brace_groups_still_blocks() {
    let many = groups(7);
    // back up out of the seven components, to the home
    let up = "/..".repeat(7);
    // the profile is named only by a group past the many others: Python's 32 expansions never reach it,
    // the full expansion is too large, and the reading by component finds it
    assert_all(
        &[
            format!("printf '%s\\n' '~/{many}{up}/Library/Application Support/{{x,Google}}'"),
            format!("echo '~/Library/Application Support/{{Google,c}}/{many}'"),
            format!("echo '~/{many}{up}/.config/{{x,chromium}}/Default'"),
            format!("python3 - <<'EOF'\np = '~/{many}{up}/.config/{{x,google-chrome}}'\nEOF"),
            // the home's own components, spelled through groups
            format!("echo '/home/{{tester,x}}/{many}{up}/.config/chromium'"),
        ],
        Verdict::Block(Rule::G3),
    );
    // a group that holds a `/` spans components: still too large to check
    let slashed = "{a/b,c}".repeat(13);
    assert_all(&[format!("echo '~/{slashed}/x'")], Verdict::TooComplex);
}

#[test]
fn the_block_line_names_unquoted_parentheses_and_a_subscript_substitution() {
    // 4. Shapes that stay blocked name the construct and the rewrite: an unquoted `(` in a path or among
    // find's words (zsh reads a glob group or qualifiers), and a `[` with a substitution before its `]`
    for (command, hint) in [
        (
            "ls src/routes/(site)/track src/routes/(site)",
            GLOB_PAREN_HINT,
        ),
        (
            "find app/(dashboard) app/(orbit) -name '*.tsx'",
            GLOB_PAREN_HINT,
        ),
        (
            "orb run -m lab -u root find / -xdev ( -path /proc -o -path /sys ) -prune -o -name ca.pem -print",
            GLOB_PAREN_HINT,
        ),
        ("unset 'a[`id`]'", SUBSCRIPT_HINT),
        (
            "timeout 175 bash -c 'until [ \"$(grep -cE x run.log)\" -ge 17 ]; do sleep 5; done'",
            SUBSCRIPT_HINT,
        ),
    ] {
        let r = hook(command);
        assert_eq!(r.code, 2, "{command}");
        assert!(r.stderr.contains(TOO_COMPLEX), "{command}: {}", r.stderr);
        assert_eq!(r.stderr.matches(hint).count(), 1, "{command}: {}", r.stderr);
        assert_eq!(r.stderr.matches('\n').count(), 1, "{command}");
    }
    // the rewrites the hints name are allowed
    for command in [
        "ls 'src/routes/(site)/track' 'src/routes/(site)'",
        "find app/\\(dashboard\\) -name '*.tsx'",
        "find / -xdev \\( -path /proc -o -path /sys \\) -prune -o -name ca.pem -print",
        "grep -cE x run.log",
    ] {
        assert_eq!(hook(command).code, 0, "{command}");
    }
    // a function definition, `$(`, `$((`, `((`, an array, a subshell and code in a heredoc are not glob
    // parentheses
    for command in [
        "f() { sh; }; echo x | f",
        "echo $(( 1 + 2 ))",
        "a=(1); unset 'a[`id`]'",
        "cd x && (unset 'a[`id`]')",
        "cat <<A | python3 - | sh\nprint(1)\nA",
    ] {
        assert!(!hook(command).stderr.contains(GLOB_PAREN_HINT), "{command}");
    }
}
