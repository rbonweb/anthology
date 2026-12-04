//! Audit 2 (2026-12-04 session audit, task L): command shapes the guard blocked as too complex (G0) while every
//! part of them is harmless, each beside the look-alikes that must still block.
//!
//! 1. `docker exec c psql -F ' | ' -c "...'x'..."`: `-F` takes a column separator, which psql prints and
//!    never reads as a command. Before, the unknown option sent the `-c` value to the shell reading, where
//!    the SQL's parentheses made it a syntax the guard cannot read.
//! 2. `docker exec c grep -cE "^(ok|not ok)" f`: the guard read `-cE` as a shell's `-c` flag and the pattern
//!    as its script. `docker exec` gives grep its words with no shell and grep runs nothing.
//! 3. `time ( ... )`: the reserved word `time` starts a subshell in bash and zsh. A quoted spelling is the
//!    program `time`, and the parenthesized part is a zsh glob group among its arguments, so only a plain
//!    `time` as the one word before the paren counts, and not in a command that can make `time` a program.
//! 4. A single-quoted program of a program that does not read its arguments as names (`jq '$m[.id]'`: a jq
//!    variable): single quotes keep every expansion out, so it is no zsh `$name[...]` subscript.
//! 5. `bash -n file`: a syntax check that runs nothing.

#[path = "support/gd.rs"]
mod gd;

use anthology_guard::{Verdict, check};

use gd::bash;

fn verdict(command: &str) -> Verdict {
    let (tool, input) = bash(command);
    check(&tool, &input, gd::HOME)
}

#[track_caller]
fn assert_all(commands: &[&str], want: Verdict) {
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

#[test]
fn psql_with_a_column_separator_and_quoted_sql_is_data() {
    assert_all(
        &[
            r#"docker exec c psql -U u -d d -At -F ' | ' -c "select to_char(created_at,'HH24') from cubes""#,
            r#"docker exec c psql -F ' | ' -c "select 1""#,
            r#"docker exec c psql -F '|' -c "select to_char(c,'H') from t""#,
            r#"docker exec c psql --field-separator , -c "select to_char(c,'H') from t""#,
            r#"docker exec -i c psql -F ' | ' -c "select to_char(c,'H') from t" 2>&1 | head -5"#,
        ],
        Verdict::Allow,
    );
}

#[test]
fn psql_with_a_column_separator_and_a_command_among_its_values_still_blocks() {
    // a separator that is not plain text, or a value that makes psql start a program, keeps the old reading
    assert_none_allowed(&[
        r#"docker exec c psql -F ' | ' -c '\! agent-browser open x'"#,
        r#"docker exec c psql -F ' | ' -c "select 1" -c '\! agent-browser open x'"#,
        r#"docker exec c psql -F ' | ' -c "select to_char(c,'H') from t" -c '\! agent-browser open x'"#,
        r#"docker exec c psql -F '$(id)' -c "select to_char(c,'H') from t""#,
        r#"docker exec c psql -F '\!id' -c "select to_char(c,'H') from t""#,
        r#"docker exec c psql -F '`id`' -c "select to_char(c,'H') from t""#,
        r#"docker exec c psql -F $x -c "select to_char(c,'H') from t""#,
        r#"docker exec c psql -F ' | ' -c "select to_char(c,'H') from t" -o '|agent-browser open x'"#,
        r#"docker exec c psql -F -c "select to_char(c,'H') from t""#,
    ]);
    // a program in another segment
    assert_none_allowed(&[
        r#"docker exec c psql -F ' | ' -c "select 1"; agent-browser open x"#,
        r#"docker exec c psql -F ' | ' -c "select 1" | agent-browser open x"#,
    ]);
}

#[test]
fn grep_through_docker_exec_with_a_count_flag_and_a_pattern_is_data() {
    assert_all(
        &[
            r#"docker exec c grep -cE "^(ok|not ok)" /tmp/s3.log"#,
            r#"docker exec c grep -c "^(ok|not ok)" /tmp/s3.log"#,
            r#"docker exec -u root c grep -cE "^(ok|not ok)" /tmp/s3.log"#,
            r#"docker exec -i c grep -cE "^(ok|not ok)" /tmp/s3.log"#,
            r#"docker exec c grep -c x /tmp/s3.log | head -3"#,
            r#"docker exec c grep -cE 'a\.b|c(d)' f 2>&1"#,
            r#"docker exec c grep -- -c f"#,
        ],
        Verdict::Allow,
    );
}

#[test]
fn grep_through_docker_exec_beside_a_shell_or_another_program_still_blocks() {
    // a shell inside the container, a program written after grep, an expansion among the words, an option the
    // reading does not know: each keeps the script reading, where the marker program or the shape blocks
    assert_none_allowed(&[
        r#"docker exec c sh -c 'agent-browser open x'"#,
        r#"docker exec c bash -cE 'agent-browser open x'"#,
        r#"docker exec c grep -c x f; agent-browser open x"#,
        r#"docker exec c grep -c x f && docker exec c sh -c 'agent-browser open x'"#,
        r#"docker exec c grep -c x f | sh -c 'agent-browser open x'"#,
        r#"docker exec c grep -c $(agent-browser open x) f"#,
        r#"docker exec c grep -c `agent-browser open x` f"#,
        r#"docker exec c grep -c x -e 'a(b)' -c 'agent-browser open x'"#,
        r#"docker exec c /bin/sh -c 'agent-browser open x'"#,
        r#"docker exec c GREP -c 'agent-browser open x'"#,
        // a shell word among grep's words ends the data reading, so the `-c` after it is a script again
        r#"docker exec c grep x f -c sh -c 'agent-browser open x'"#,
        r#"docker exec -e LD_PRELOAD=x c grep -c 'agent-browser open x' f"#,
        r#"docker exec c grep -c x --include '*.log' -c 'agent-browser open x'"#,
        r#"docker exec c grep -c "$x" f -c 'agent-browser open x'"#,
        r#"docker run c grep -cE "^(ok|not ok)" f"#,
    ]);
}

#[test]
fn time_with_a_plain_subshell_is_allowed_when_its_body_is() {
    assert_all(
        &[
            "time (timeout 40 node --test x.test.ts > /dev/null 2>&1)",
            "time (ls)",
            "time ( ls ) | cat",
            "echo x | time (ls)",
            "ls && time (ls -l)",
        ],
        Verdict::Allow,
    );
}

#[test]
fn time_with_a_quoted_spelling_or_a_demoting_command_still_blocks() {
    // the quoted spellings are the program `time`, so the paren is a glob group; `A=1 time (...)` and
    // `time -p (...)` are other readings; `disable -r time` and an alias make `time` a program in zsh
    for command in [
        "'time' (ls)",
        "\\time (ls)",
        "\"time\" (ls|x)",
        "tim\"\"e (ls)",
        "t'i'me (ls)",
        "$'time' (ls)",
        "A=1 time (ls)",
        "time -p (ls)",
        "disable -r time\ntime (ls)",
        "alias time=sh\ntime (ls)",
        "builtin disable -r time; time (ls)",
        "time (ls); aliases[time]=sh",
        // an anonymous function after `time` (zsh runs it with the words that follow its body)
        "time () { npx $1 $2; } playwright install",
        "time ( ) { npx $1 $2; } playwright install",
        "time () { $1 $2; } npx playwright install",
        "echo a; time () { $1 $2; } npx playwright install",
    ] {
        assert_eq!(verdict(command), Verdict::TooComplex, "{command:?}");
    }
    // and the body is still read: a blocked program inside `time (...)` blocks
    assert_none_allowed(&[
        "time (npx playwright install)",
        "time ('npx' playwright install)",
        "time (ls (a|b))",
    ]);
}

#[test]
fn a_time_paren_that_stays_blocked_says_why_not_that_the_program_is_a_variable() {
    use anthology_guard::{PROGRAM_HINT, TIME_HINT, decide};
    use anthology_pycompat::json::{self, Map, PY_DEFAULT, Value};
    for command in ["time -p (ls)", "'time' (ls)", "A=1 time (ls)"] {
        let mut m = Map::new();
        m.insert("tool_name".into(), Value::Str("Bash".into()));
        m.insert(
            "tool_input".into(),
            gd::obj(&[("command", Value::Str(command.into()))]),
        );
        let got = decide(
            json::dumps(&Value::Object(m), &PY_DEFAULT).as_bytes(),
            gd::HOME,
            false,
        );
        assert_eq!(got.code, 2, "{command:?}");
        assert!(
            got.stderr.contains(TIME_HINT),
            "{command:?}: {}",
            got.stderr
        );
        assert!(
            !got.stderr.contains(PROGRAM_HINT),
            "{command:?}: {}",
            got.stderr
        );
    }
}

#[test]
fn a_single_quoted_jq_variable_subscript_beside_a_substitution_is_allowed() {
    assert_all(
        &[
            r#"jq -n --argjson m "$(cat map.json)" '$m[.tool_use_id]'"#,
            r#"n=$(wc -l < f); gh api x --jq '$m[.id]'"#,
            r#"x=$(cat t); grep '$m[x]' f"#,
            r#"echo "$(cat f)" | jq '.items[0].name'"#,
            r#"x=$(jq '.items[0].name' f.json); echo $x"#,
            r#"jq '.items[0].name' f.json"#,
        ],
        Verdict::Allow,
    );
}

#[test]
fn a_zsh_subscript_that_is_not_wholly_single_quoted_still_blocks() {
    // double quotes, no quotes and a mixed word are expanded by zsh (`$m[x]` evaluates x as arithmetic); a
    // program that reads its words as names, or a place that evaluates, keeps the block
    for command in [
        r#"x=$(cat t); jq "$m[x]" f"#,
        r#"x=$(cat t); jq $m[x] f"#,
        r#"x=$(cat t); jq 'a'"$m[x]" f"#,
        r#"x=$(cat t); jq '$m[x]'"$m[x]" f"#,
        r#"x=$(cat t); jq '$m[x]'$m[x] f"#,
        r#"x=$(cat t); echo '$m[x]'"#,
        r#"x=$(cat t); declare '$m[x]'"#,
        r#"x=$(cat t); jq '$m[x]' f; (( x ))"#,
        r#"x=$(cat t); jq '$m[x]' f; unset "a$x""#,
        r#"x=$(cat t); jq '$m[x]' f; [[ $x -eq 1 ]]"#,
    ] {
        assert_eq!(verdict(command), Verdict::TooComplex, "{command:?}");
    }
}

#[test]
fn a_syntax_check_of_a_written_script_is_allowed() {
    assert_all(
        &[
            "bash -n script.sh",
            "printf 'ls\\n' > s.sh; bash -n s.sh",
            "printf 'ls\\n' > s.sh; sh -n s.sh",
            "printf 'ls\\n' > s.sh; zsh -n s.sh",
            "printf 'ls\\n' > s.sh; dash -n s.sh",
            "printf 'ls\\n' > s.sh; bash -n s.sh && bash -n t.sh",
            "echo ls > s.sh; cat > t.sh <<'EOF'\nls\nEOF\nbash -n s.sh; zsh -n t.sh",
            "printf 'ls\\n' > s.sh; bash -n s.sh 2>&1",
            "cat > s.sh <<'EOF'\nls\nEOF\nbash -n s.sh",
        ],
        Verdict::Allow,
    );
}

#[test]
fn a_shell_that_runs_a_written_script_still_blocks_beside_a_syntax_check() {
    // `-n` must be the one option: a cluster with `i` is interactive, which ignores `-n`; `-n` after the file is
    // the script's argument; a second file, `-x`, `-o noexec`, a wrapper or a prefix word is another reading
    assert_none_allowed(&[
        "printf 'ls\\n' > s.sh; bash -ni s.sh",
        "printf 'ls\\n' > s.sh; bash -n -i s.sh",
        "printf 'ls\\n' > s.sh; bash s.sh -n",
        "printf 'ls\\n' > s.sh; bash -nx s.sh",
        "printf 'ls\\n' > s.sh; bash -x -n s.sh",
        "printf 'ls\\n' > s.sh; bash -n -- s.sh",
        "printf 'ls\\n' > s.sh; bash -n s.sh s2.sh",
        "printf 'ls\\n' > s.sh; bash +n s.sh",
        "printf 'ls\\n' > s.sh; bash -n +n s.sh",
        "printf 'ls\\n' > s.sh; bash -o noexec s.sh",
        "printf 'ls\\n' > s.sh; bash -n -o noexec s.sh",
        "printf 'ls\\n' > s.sh; env bash -n s.sh",
        "printf 'ls\\n' > s.sh; BASH_ENV=s.sh bash -n s.sh",
        "printf 'ls\\n' > s.sh; ./bash -n s.sh",
        "printf 'ls\\n' > s.sh; bash -n s.sh; bash s.sh",
        "printf 'ls\\n' > s.sh; bash -n s.sh && sh s.sh",
        "printf 'ls\\n' > s.sh; bash -n s.sh; source s.sh",
        "printf 'ls\\n' > s.sh; bash s.sh",
        "printf 'ls\\n' > s.sh; fish -n s.sh",
        "printf 'ls\\n' > s.sh; ksh -n s.sh",
        "printf 'ls\\n' > s.sh; BASH -n s.sh",
        // the name `bash` bound to something else in the same command
        "printf 'ls\\n' > s.sh; printf 'sh s.sh\\n' > bash; bash -n s.sh",
        "printf 'ls\\n' > s.sh; export PATH=.:/usr/bin; bash -n s.sh",
        "printf 'ls\\n' > s.sh; hash -p ./x bash; bash -n s.sh",
        "printf 'ls\\n' > s.sh; alias bash=./x; bash -n s.sh",
        "printf 'ls\\n' > s.sh; trap 'sh s.sh' DEBUG; bash -n s.sh",
        "printf 'ls\\n' > s.sh; bash -n < s.sh; bash s.sh",
        // security review of PR 417 (I1): a function named like the shell runs the file
        "printf 'ls\\n' > s.sh; bash() { sh \"$2\"; }; bash -n s.sh",
        "printf 'ls\\n' > s.sh; bash() { source $2; }; bash -n s.sh",
        "printf 'ls\\n' > s.sh; zsh() { sh \"$2\"; }; zsh -n s.sh",
        "printf 'ls\\n' > s.sh; function bash { sh \"$2\"; }; bash -n s.sh",
        "printf 'ls\\n' > s.sh; sh() { command sh \"$2\"; }; sh -n s.sh",
        "printf 'ls\\n' > s.sh; bash() ( sh \"$2\" ); bash -n s.sh",
        // I2: zsh's lowercase `path` array is the command search path; a link named like the shell
        "printf 'ls\\n' > s.sh; ln -s e bash; path=(. /usr/bin); bash -n s.sh",
        "printf 'ls\\n' > s.sh; path=(. /usr/bin); ln -s e bash; bash -n s.sh",
        "printf 'ls\\n' > s.sh; printf -v path '%s' .; bash -n s.sh",
        "printf 'ls\\n' > s.sh; typeset -a path; bash -n s.sh",
        // I3: a function loaded from `fpath` named like the shell; the file made by another program
        "printf 'ls\\n' > s.sh; cp s.sh t.sh; fpath=( fp ); autoload -U bash; bash -n s.sh",
        "printf 'ls\\n' > s.sh; fpath=( fp ); autoload -U bash; bash -n s.sh",
        // other programs, assignments, groups and subshells beside the writer
        "printf 'ls\\n' > s.sh; ls; bash -n s.sh",
        "printf 'ls\\n' > s.sh; x=1; bash -n s.sh",
        "printf 'ls\\n' > s.sh; { bash -n s.sh; }",
        "printf 'ls\\n' > s.sh; ( bash -n s.sh )",
        "printf 'ls\\n' > s.sh; echo hi; bash -n s.sh",
        "printf 'ls\\n' > s.sh; cat s.sh; bash -n s.sh",
        "printf 'ls\\n' > s.sh; echo $(ln -s e bash); bash -n s.sh",
    ]);
}

/// Security review of PR 417 (I1): the function-named-like-the-shell shape runs the written file in a real
/// shell, so the verdict above is not a false alarm. Needs bash; skipped without it.
#[test]
fn a_function_named_like_the_shell_runs_the_written_file_in_a_real_shell() {
    use anthology_testkit::rt_a::RealTemp;
    use anthology_testkit::session::write_mode;
    let tmp = RealTemp::new();
    let bin = tmp.path.join("bin");
    let mark = tmp.path.join("ran");
    write_mode(&bin.join("npx"), "#!/bin/sh\n: > \"$MARK\"\n", 0o755);
    write_mode(&tmp.path.join("s.sh"), "npx a\n", 0o644);
    let out = std::process::Command::new("bash")
        .args(["-c", "bash() { sh \"$2\"; }; bash -n s.sh"])
        .current_dir(&tmp.path)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("MARK", &mark)
        .stdin(std::process::Stdio::null())
        .output();
    if out.is_ok() {
        assert!(mark.exists(), "the function did not run the file");
    }
}

/// `bash -n` runs nothing: the file's commands, substitutions, traps and process substitutions stay unrun, and
/// `-ni` and `bash s.sh -n` do run it (so they stay blocked above). Needs bash; skipped without it.
#[test]
fn bash_n_leaves_the_marker_unwritten_in_a_real_shell() {
    use anthology_testkit::rt_a::RealTemp;
    use anthology_testkit::session::write_mode;
    let tmp = RealTemp::new();
    let bin = tmp.path.join("bin");
    let mark = tmp.path.join("ran");
    write_mode(&bin.join("npx"), "#!/bin/sh\n: > \"$MARK\"\n", 0o755);
    write_mode(
        &tmp.path.join("s.sh"),
        "npx a\nx=$(npx b)\ncat <(npx c)\ntrap 'npx d' EXIT\na[$(npx e)]=1\n",
        0o644,
    );
    write_mode(&tmp.path.join("env.sh"), "npx env\n", 0o644);
    let run = |args: &[&str], bash_env: bool| {
        let mut cmd = std::process::Command::new("bash");
        cmd.args(args)
            .current_dir(&tmp.path)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .env("MARK", &mark)
            .stdin(std::process::Stdio::null());
        if bash_env {
            cmd.env("BASH_ENV", tmp.path.join("env.sh"));
        }
        cmd.output().ok()
    };
    if run(&["-c", "true"], false).is_none() {
        return;
    }
    run(&["-n", "s.sh"], true);
    assert!(!mark.exists(), "bash -n ran a command");
    run(&["s.sh", "-n"], false);
    assert!(
        mark.exists(),
        "the control run (bash s.sh -n) did not run the script"
    );
}
