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
//!    word it reads as a name or arithmetic itself, never in another program's argument. The command stays
//!    too complex unless every program in it is a quiet one (no `xargs`, `read`, `unset`, shell, `eval`,
//!    `printf`, `sed`, `awk`), it has no arithmetic, no `${...}`, no `$name[` and no function definition
//!    (`data_words_allowed` in anthology-shell).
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
            "export AWS_PROFILE=e2e AWS_REGION=us-east-1; F=\"Name=tag:run,Values=bench\"; echo \"instances:\"; \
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
    ]);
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
