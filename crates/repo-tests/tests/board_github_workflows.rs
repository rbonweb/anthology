//! `plugins/anthology/board/github`: the four opt-in GitHub workflows of the board and the scripts
//! they run. The parsing lives in the scripts, so these tests run the scripts on sample input with
//! a stub `gh` first on PATH. The stub records every call (one file per call, arguments split by
//! NUL) and answers from a `case` list the test writes; a call the list does not know fails. No
//! network, no GitHub, no real `gh` and no `jq` (the scripts filter with `gh --jq`).
//!
//! The YAML tests pin what makes the workflows safe: the PR title, body and branch name reach a
//! script only through `env:`, no workflow checks out PR code, and each job asks for the least
//! permission.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use repo_tests::repo;
use repo_tests::yaml::{self, Yaml};
use tempfile::TempDir;

const SCRIPTS: &str = "plugins/anthology/board/github/scripts";
const WORKFLOWS: &str = "plugins/anthology/board/github/workflows";
const INSTALLED_SCRIPTS: &str = ".github/anthology/scripts";

/// Where the scripts will live in a user's repo, and the bash the macOS runners have (3.2).
const BASH: &str = "/bin/bash";

const GENERAL_MARKER: &str = "<!-- anthology-board -->";
const REMINDER_MARKER: &str = "<!-- anthology-board:reminder -->";

/// A stub `gh`: logs each call, then answers from the test's `case "$args" in ... esac`.
const GH_PRELUDE: &str = r#"#!/bin/sh
n=$(ls "$FAKE_DIR/calls" | wc -l | tr -d ' ')
n=$((n + 1))
printf '%s\0' "$@" > "$FAKE_DIR/calls/$(printf '%04d' "$n")"
args="$*"
"#;

struct Fake {
    dir: TempDir,
}

impl Fake {
    /// `responder` is the `case "$args" in ... esac` text; an unmatched call fails the run.
    fn new(responder: &str) -> Fake {
        let dir = TempDir::new().unwrap();
        for sub in ["bin", "calls", "work"] {
            fs::create_dir(dir.path().join(sub)).unwrap();
        }
        let gh = dir.path().join("bin/gh");
        let text = format!(
            "{GH_PRELUDE}case \"$args\" in\n{responder}\n*) echo \"unexpected gh call: $args\" >&2; exit 9 ;;\nesac\n"
        );
        fs::write(&gh, text).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
        Fake { dir }
    }

    fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// `bash <script> args`, in a clean environment where `gh` is the stub.
    fn command(&self, script: &str, args: &[&str], env: &[(&str, &str)]) -> Command {
        let mut cmd = Command::new(BASH);
        cmd.arg(repo::path(&format!("{SCRIPTS}/{script}")))
            .args(args)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.dir.path().join("bin").display()),
            )
            .env("HOME", self.work())
            .env("FAKE_DIR", self.dir.path())
            .env("GITHUB_REPOSITORY", "o/r")
            .env("GH_TOKEN", "unused")
            .envs(env.iter().copied())
            .current_dir(self.work());
        cmd
    }

    fn run(&self, script: &str, args: &[&str], env: &[(&str, &str)]) -> Output {
        self.command(script, args, env).output().unwrap()
    }

    /// Every `gh` call so far, oldest first, as its argument list.
    fn calls(&self) -> Vec<Vec<String>> {
        let mut names: Vec<_> = fs::read_dir(self.dir.path().join("calls"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        names.sort();
        names
            .iter()
            .map(|p| {
                let raw = fs::read(p).unwrap();
                let mut parts: Vec<String> = raw
                    .split(|b| *b == 0)
                    .map(|s| String::from_utf8_lossy(s).into_owned())
                    .collect();
                parts.pop(); // the text after the last NUL
                parts
            })
            .collect()
    }

    /// The calls that write: `--method POST|DELETE|...` (every read in these scripts is a GET).
    fn writes(&self) -> Vec<Vec<String>> {
        self.calls()
            .into_iter()
            .filter(|c| c.windows(2).any(|w| w[0] == "--method" && w[1] != "GET"))
            .collect()
    }
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn ok(o: &Output) {
    assert!(o.status.success(), "failed: {}", stderr(o));
}

/// The values of `key=...` arguments in a call (`-f key=value`).
fn fields(call: &[String], key: &str) -> Vec<String> {
    call.iter()
        .filter_map(|a| a.strip_prefix(&format!("{key}=")))
        .map(str::to_string)
        .collect()
}

fn path_of(call: &[String]) -> &str {
    call.iter()
        .find(|a| a.starts_with("repos/"))
        .map_or("", String::as_str)
}

fn method_of(call: &[String]) -> &str {
    call.windows(2)
        .find(|w| w[0] == "--method")
        .map_or("GET", |w| w[1].as_str())
}

// ---------------------------------------------------------------------------------------------
// deployment-steps.sh: the parsing of the PR body
// ---------------------------------------------------------------------------------------------

/// Runs the parser on `body` in an empty folder; returns what it printed. The folder must stay
/// empty: a body that ran as shell code could write there.
fn steps(body: &str) -> String {
    let fake = Fake::new("");
    let mut child = fake
        .command("deployment-steps.sh", &[], &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    ok(&out);
    assert_eq!(stderr(&out), "", "the parser must not print to stderr");
    let left: Vec<_> = fs::read_dir(fake.work()).unwrap().collect();
    assert!(left.is_empty(), "the parser wrote files: {left:?}");
    assert!(fake.calls().is_empty(), "the parser must not call gh");
    stdout(&out)
}

#[test]
fn none_in_any_case_means_no_server_command() {
    for word in ["None", "none", "NONE", "  None  ", "None.", "\tnone\t"] {
        let body = format!(
            "## Summary\nA change.\n\n## Deployment steps\n{word}\n\n## Owner needs\nnone\n"
        );
        assert_eq!(steps(&body), "", "{word:?}");
    }
}

#[test]
fn none_at_the_end_of_the_body_and_with_windows_line_ends() {
    assert_eq!(steps("## Deployment steps\nNone"), "");
    assert_eq!(
        steps("## Deployment steps\r\nNone\r\n\r\n## Owner needs\r\nx\r\n"),
        ""
    );
}

#[test]
fn empty_missing_and_comment_only_sections_need_nothing() {
    assert_eq!(steps(""), "");
    assert_eq!(steps("   \n\n"), "");
    assert_eq!(steps("## Summary\nNo deployment section here.\n"), "");
    assert_eq!(steps("## Deployment steps\n\n## Owner needs\nx\n"), "");
    assert_eq!(steps("## Deployment steps\n"), "");
    assert_eq!(
        steps(
            "## Deployment steps\n<!-- Write the command, the host group and the check, or None. -->\n\n## Owner needs\nx\n"
        ),
        ""
    );
    // A comment over several lines, then the word None.
    assert_eq!(
        steps("## Deployment steps\n<!--\nlong\ncomment\n-->\nNone\n## Owner needs\nx\n"),
        ""
    );
    // A comment on the same line as the word.
    assert_eq!(
        steps("## Deployment steps\nNone <!-- nothing to run -->\n"),
        ""
    );
}

#[test]
fn a_command_list_is_copied_as_written() {
    let section = "<!-- host group: web -->\n```sh\nsudo systemctl restart anthology\n# a comment line in the code block\n```\nCheck: `curl -f https://example.com/health` returns 200.\n\n### Rollback\nsudo systemctl start old";
    let body = format!(
        "## Summary\nA change.\n\n## Deployment steps\n{section}\n\n## Owner needs\nnone\n"
    );
    let expected = section.replace("<!-- host group: web -->\n", "");
    assert_eq!(steps(&body), format!("{expected}\n"));
}

#[test]
fn words_that_only_start_with_none_are_commands() {
    assert_eq!(
        steps("## Deployment steps\nNone of the old hosts: run it on web-2\n"),
        "None of the old hosts: run it on web-2\n"
    );
    assert_eq!(
        steps("## Deployment steps\nNone\nrun it by hand\n"),
        "None\nrun it by hand\n"
    );
}

#[test]
fn heading_match_is_case_insensitive_and_at_any_of_four_levels() {
    assert_eq!(steps("## DEPLOYMENT STEPS\nrun x\n"), "run x\n");
    assert_eq!(
        steps("### Deployment Steps ###\nrun x\n## Next\ny\n"),
        "run x\n"
    );
    assert_eq!(steps("# Deployment steps\nrun x\n"), "run x\n");
    // Text that only mentions the words is not a heading.
    assert_eq!(steps("The deployment steps are easy.\nrun x\n"), "");
}

#[test]
fn a_heading_like_line_inside_a_code_block_does_not_end_the_section() {
    let body =
        "## Deployment steps\n```\n## not a heading\n# neither\n```\nafter\n## Owner needs\nx\n";
    assert_eq!(
        steps(body),
        "```\n## not a heading\n# neither\n```\nafter\n"
    );
}

#[test]
fn injection_attempts_stay_plain_text() {
    let attack = "`touch PWNED`\n$(touch PWNED)\n${IFS}$(id)\n\"; touch PWNED; \"\n'; rm -rf / #\n$HOME %s \\n <script>alert(1)</script>";
    let body = format!("## Deployment steps\n{attack}\n");
    assert_eq!(steps(&body), format!("{attack}\n"));
    // The same text as the entire section does not turn into the word None.
    assert_eq!(
        steps("## Deployment steps\n$(echo None)\n"),
        "$(echo None)\n"
    );
    assert_eq!(steps("## Deployment steps\n`echo None`\n"), "`echo None`\n");
}

// ---------------------------------------------------------------------------------------------
// label-server-command.sh
// ---------------------------------------------------------------------------------------------

const COMMAND_BODY: &str =
    "## Deployment steps\nsudo systemctl restart anthology\n\n## Owner needs\nnone\n";
const NONE_BODY: &str = "## Deployment steps\nNone\n\n## Owner needs\nnone\n";

fn label_run(current_labels: &str, body: &str) -> (Fake, Output) {
    let fake = Fake::new(&format!(
        "\"api repos/o/r/issues/7 --jq\"*) printf '{current_labels}' ;;\n\"api --method\"*) ;;"
    ));
    let out = fake.run(
        "label-server-command.sh",
        &[],
        &[("PR_NUMBER", "7"), ("PR_BODY", body)],
    );
    (fake, out)
}

#[test]
fn a_command_adds_the_label() {
    let (fake, out) = label_run("bug\\n", COMMAND_BODY);
    ok(&out);
    let writes = fake.writes();
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert_eq!(method_of(&writes[0]), "POST");
    assert_eq!(path_of(&writes[0]), "repos/o/r/issues/7/labels");
    assert_eq!(fields(&writes[0], "labels[]"), ["needs:server-command"]);
}

#[test]
fn none_removes_the_label() {
    let (fake, out) = label_run("bug\\nneeds:server-command\\n", NONE_BODY);
    ok(&out);
    let writes = fake.writes();
    assert_eq!(writes.len(), 1, "{writes:?}");
    assert_eq!(method_of(&writes[0]), "DELETE");
    assert_eq!(
        path_of(&writes[0]),
        "repos/o/r/issues/7/labels/needs%3Aserver-command"
    );
}

#[test]
fn a_label_that_is_already_right_is_left_alone() {
    let (fake, out) = label_run("needs:server-command\\n", COMMAND_BODY);
    ok(&out);
    assert!(fake.writes().is_empty());
    let (fake, out) = label_run("bug\\n", NONE_BODY);
    ok(&out);
    assert!(fake.writes().is_empty());
    // An empty or missing body counts as no command.
    let (fake, out) = label_run("", "");
    ok(&out);
    assert!(fake.writes().is_empty());
}

#[test]
fn a_hostile_body_is_never_run_or_sent_on() {
    let body = "## Deployment steps\n`touch PWNED`\n$(touch PWNED)\n\"; touch PWNED; \"\n";
    let (fake, out) = label_run("", body);
    ok(&out);
    assert!(!fake.work().join("PWNED").exists());
    assert_eq!(fake.writes().len(), 1);
    // The body is parsed in the script; no gh call carries any of it.
    for call in fake.calls() {
        assert!(!call.join(" ").contains("PWNED"), "{call:?}");
    }
}

#[test]
fn a_pr_number_that_is_not_a_number_stops_the_script() {
    let fake = Fake::new("");
    let out = fake.run(
        "label-server-command.sh",
        &[],
        &[("PR_NUMBER", "7; touch PWNED"), ("PR_BODY", COMMAND_BODY)],
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(fake.calls().is_empty());
    assert!(!fake.work().join("PWNED").exists());
}

// ---------------------------------------------------------------------------------------------
// server-command-issue.sh
// ---------------------------------------------------------------------------------------------

fn issue_run(existing_comments: &str, body: &str, title: &str, merged_by: &str) -> (Fake, Output) {
    let fake = Fake::new(&format!(
        "\"api --paginate repos/o/r/issues/7/comments --jq\"*) printf '{existing_comments}' ;;\n\
         \"api --method POST repos/o/r/issues -f\"*) echo 42 ;;\n\
         \"api --method POST repos/o/r/issues/7/comments -f\"*) ;;"
    ));
    let out = fake.run(
        "server-command-issue.sh",
        &[],
        &[
            ("PR_NUMBER", "7"),
            ("PR_TITLE", title),
            ("PR_BODY", body),
            ("MERGED_BY", merged_by),
        ],
    );
    (fake, out)
}

#[test]
fn a_merged_pr_opens_one_issue_with_the_steps_and_a_link_comment() {
    let title = "Fix `rm -rf /` and $(touch PWNED)";
    let (fake, out) = issue_run("", COMMAND_BODY, title, "octocat");
    ok(&out);
    let writes = fake.writes();
    assert_eq!(writes.len(), 2, "{writes:?}");

    let issue = &writes[0];
    assert_eq!(path_of(issue), "repos/o/r/issues");
    assert_eq!(
        fields(issue, "title"),
        [format!("Run after merge: {title}")]
    );
    assert_eq!(fields(issue, "assignees[]"), ["octocat"]);
    assert_eq!(
        fields(issue, "labels[]"),
        ["needs:owner-action", "needs:server-command"]
    );
    let body = &fields(issue, "body")[0];
    assert!(body.contains("sudo systemctl restart anthology"), "{body}");
    assert!(body.contains("- [ ] Done, and the check passed"), "{body}");
    assert!(body.contains("https://github.com/o/r/pull/7"), "{body}");
    assert!(body.contains("automated workflow"), "{body}");
    assert!(body.contains(GENERAL_MARKER), "{body}");
    // The command comes last, so an open code fence in it cannot hide the checkbox.
    assert!(body.find("- [ ] Done").unwrap() < body.find("sudo systemctl").unwrap());

    let note = &writes[1];
    assert_eq!(path_of(note), "repos/o/r/issues/7/comments");
    let text = &fields(note, "body")[0];
    assert!(text.contains("#42"), "{text}");
    assert!(text.contains(GENERAL_MARKER), "{text}");
    assert!(text.contains("automated workflow"), "{text}");
    assert!(!fake.work().join("PWNED").exists());
}

#[test]
fn the_title_is_one_line_and_short_enough() {
    let long = "x".repeat(400);
    let (fake, out) = issue_run("", COMMAND_BODY, &format!("a\r\nb {long}"), "octocat");
    ok(&out);
    let title = fields(&fake.writes()[0], "title").remove(0);
    assert!(title.starts_with("Run after merge: a  b x"), "{title}");
    assert!(!title.contains('\n') && !title.contains('\r'));
    assert!(title.chars().count() <= 250, "{}", title.len());
}

#[test]
fn a_hostile_body_is_copied_as_text_and_never_run() {
    let body = "## Deployment steps\n`touch PWNED`\n$(touch PWNED)\n```\n";
    let (fake, out) = issue_run("", body, "t", "octocat");
    ok(&out);
    assert!(!fake.work().join("PWNED").exists());
    let issue_body = fields(&fake.writes()[0], "body").remove(0);
    assert!(
        issue_body.contains("`touch PWNED`\n$(touch PWNED)\n```"),
        "{issue_body}"
    );
}

#[test]
fn a_second_run_opens_nothing() {
    let seen = "an earlier note\\n<!-- anthology-board:server-command-issue -->\\n";
    let (fake, out) = issue_run(seen, COMMAND_BODY, "t", "octocat");
    ok(&out);
    assert!(fake.writes().is_empty());
}

#[test]
fn an_unknown_merger_means_no_assignee() {
    let (fake, out) = issue_run("", COMMAND_BODY, "t", "");
    ok(&out);
    assert!(fields(&fake.writes()[0], "assignees[]").is_empty());
}

#[test]
fn a_label_with_no_steps_still_opens_an_issue_that_says_so() {
    let (fake, out) = issue_run("", NONE_BODY, "t", "octocat");
    ok(&out);
    let body = fields(&fake.writes()[0], "body").remove(0);
    assert!(body.contains("empty or says None"), "{body}");
    assert!(body.contains("- [ ] Done, and the check passed"), "{body}");
}

// ---------------------------------------------------------------------------------------------
// release-comments.sh
// ---------------------------------------------------------------------------------------------

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .expect("git is installed");
    assert!(out.status.success(), "git {args:?}: {}", stderr(&out));
    stdout(&out).trim().to_string()
}

/// A commit with the next number; returns its hash.
fn commit(dir: &Path, name: &str) -> String {
    git(dir, &["commit", "-q", "--allow-empty", "-m", name]);
    git(dir, &["rev-parse", "HEAD"])
}

struct Release {
    fake: Fake,
    b: String,
    x: String,
    c: String,
}

/// History: A (anthology--v0.1.0), B, X (other--v9.9.9, another series), C (anthology--v0.2.0).
/// Pull requests: B is #11 (closes #5, has release:next-batch and needs:restart), X is #12
/// (already commented for this tag), C is #13.
fn release_fixture() -> Release {
    // The responder needs the hashes, which need the repo, which lives in the fake's work folder.
    let probe = Fake::new("");
    let dir = probe.work();
    git(&dir, &["init", "-q", "-b", "main"]);
    commit(&dir, "a");
    git(&dir, &["tag", "anthology--v0.1.0"]);
    let b = commit(&dir, "b");
    let x = commit(&dir, "x");
    git(&dir, &["tag", "other--v9.9.9"]);
    let c = commit(&dir, "c");
    git(&dir, &["tag", "anthology--v0.2.0"]);

    let responder = format!(
        r#""api repos/o/r/commits/{b}/pulls --jq"*) echo 11 ;;
"api repos/o/r/commits/{x}/pulls --jq"*) echo 12 ;;
"api repos/o/r/commits/{c}/pulls --jq"*) echo 13 ;;
"pr view 11 --repo o/r --json"*) echo 5 ;;
"pr view 12 --repo o/r --json"*) ;;
"pr view 13 --repo o/r --json"*) ;;
"api repos/o/r/issues/11 --jq"*) printf 'release:next-batch\nneeds:restart\n' ;;
"api repos/o/r/issues/5 --jq"*) printf 'release:next-batch\nbug\n' ;;
"api repos/o/r/issues/12 --jq"*) printf 'release:next-batch\n' ;;
"api repos/o/r/issues/13 --jq"*) ;;
"api --paginate repos/o/r/issues/12/comments --jq"*) printf 'Released in anthology--v0.2.0\n<!-- anthology-board:released:anthology--v0.2.0 -->\n' ;;
"api --paginate repos/o/r/issues/"*"/comments --jq"*) printf 'a human comment\n' ;;
"api --method"*) ;;"#
    );
    // Rebuild the stub in the same folder: the repo stays, the gh script changes.
    let gh = probe.dir.path().join("bin/gh");
    let text = format!(
        "{GH_PRELUDE}case \"$args\" in\n{responder}\n*) echo \"unexpected gh call: $args\" >&2; exit 9 ;;\nesac\n"
    );
    fs::write(&gh, text).unwrap();
    Release {
        fake: probe,
        b,
        x,
        c,
    }
}

#[test]
fn a_release_comments_on_prs_since_the_previous_tag_of_the_same_series() {
    let r = release_fixture();
    let out = r
        .fake
        .run("release-comments.sh", &["anthology--v0.2.0"], &[]);
    ok(&out);

    let writes = r.fake.writes();
    let comments: BTreeMap<String, String> = writes
        .iter()
        .filter(|c| method_of(c) == "POST")
        .map(|c| {
            let item = path_of(c)
                .trim_start_matches("repos/o/r/issues/")
                .trim_end_matches("/comments")
                .to_string();
            (item, fields(c, "body").remove(0))
        })
        .collect();
    // #11 and its issue #5, and #13. Not #12 (marked already), though it is in the range: the
    // other series' tag does not cut the range short.
    assert_eq!(
        comments.keys().map(String::as_str).collect::<Vec<_>>(),
        ["11", "13", "5"],
        "{writes:?} {} {} {}",
        r.b,
        r.x,
        r.c
    );
    for body in comments.values() {
        assert!(body.starts_with("Released in anthology--v0.2.0"), "{body}");
        assert!(body.contains("automated workflow"), "{body}");
        assert!(body.contains(GENERAL_MARKER), "{body}");
        assert!(
            body.contains("<!-- anthology-board:released:anthology--v0.2.0 -->"),
            "{body}"
        );
    }
    // Only the item with needs:restart asks for a restart.
    assert!(comments["11"].contains("restart Claude Code"));
    assert!(!comments["13"].contains("restart"));
    assert!(!comments["5"].contains("restart"));

    // release:next-batch comes off every item that has it, the marked #12 too.
    let removed: BTreeSet<&str> = writes
        .iter()
        .filter(|c| method_of(c) == "DELETE")
        .map(|c| path_of(c))
        .collect();
    assert_eq!(
        removed,
        BTreeSet::from([
            "repos/o/r/issues/11/labels/release%3Anext-batch",
            "repos/o/r/issues/12/labels/release%3Anext-batch",
            "repos/o/r/issues/5/labels/release%3Anext-batch",
        ])
    );
    // Nothing else is written, and #14 and needs:restart are left alone.
    assert_eq!(writes.len(), comments.len() + removed.len());
}

#[test]
fn the_first_tag_of_a_series_has_nothing_to_comment_on() {
    let r = release_fixture();
    let out = r
        .fake
        .run("release-comments.sh", &["anthology--v0.1.0"], &[]);
    ok(&out);
    assert!(r.fake.calls().is_empty());
}

#[test]
fn a_tag_with_odd_characters_is_refused_before_anything_runs() {
    let r = release_fixture();
    for tag in [
        "v1;touch PWNED",
        "v1$(touch PWNED)",
        "v1`touch PWNED`",
        "v1-->x",
        "-v1",
        "v 1",
        "",
    ] {
        let out = r.fake.run("release-comments.sh", &[tag], &[]);
        assert!(!out.status.success(), "{tag:?} must fail");
        assert!(r.fake.calls().is_empty(), "{tag:?}");
        assert!(!r.fake.work().join("PWNED").exists(), "{tag:?}");
    }
}

#[test]
fn an_unknown_tag_is_an_error() {
    let r = release_fixture();
    let out = r.fake.run("release-comments.sh", &["v7.7.7"], &[]);
    assert_eq!(out.status.code(), Some(2));
    assert!(r.fake.calls().is_empty());
}

// ---------------------------------------------------------------------------------------------
// reminders.sh
// ---------------------------------------------------------------------------------------------

const NOW: u64 = 2_000_000_000;
const DAY: u64 = 86_400;

fn list_call(label: &str) -> String {
    format!(
        "\"api --method GET --paginate repos/o/r/issues -f state=open -f labels={label} -f per_page=100 --jq\"*)"
    )
}

#[test]
fn reminders_go_to_old_items_with_no_recent_reminder_and_change_nothing_else() {
    let t = |days: u64| NOW - days * DAY;
    let responder = format!(
        r#"{decision} printf '1\t{a}\n2\t{b}\n5\t{a}\n' ;;
{review} printf '5\t{a}\n4\t{a}\n3\t{a}\n' ;;
{action} ;;
{server} ;;
"api --paginate repos/o/r/issues/1/comments --jq"*) ;;
"api --paginate repos/o/r/issues/3/comments --jq"*) echo {r3} ;;
"api --paginate repos/o/r/issues/4/comments --jq"*) printf '{r4a}\n{r4b}\n' ;;
"api --paginate repos/o/r/issues/5/comments --jq"*) ;;
"api --method POST repos/o/r/issues/"*"/comments -f body="*) ;;"#,
        decision = list_call("needs:owner-decision"),
        review = list_call("needs:owner-review"),
        action = list_call("needs:owner-action"),
        server = list_call("needs:server-command"),
        a = t(4),
        b = t(1),
        r3 = t(1),
        r4a = t(9),
        r4b = t(5),
    );
    let fake = Fake::new(&responder);
    let now = NOW.to_string();
    let out = fake.run("reminders.sh", &[], &[("ANTHOLOGY_BOARD_NOW", &now)]);
    ok(&out);

    let calls = fake.calls();
    // The only writes are comments, one per due item: #1, #4 and #5 (once, though it has two
    // labels). #2 is too young; #3 had a reminder a day ago.
    let writes = fake.writes();
    let posted: Vec<&str> = writes.iter().map(|c| path_of(c)).collect();
    assert_eq!(
        posted,
        [
            "repos/o/r/issues/1/comments",
            "repos/o/r/issues/4/comments",
            "repos/o/r/issues/5/comments",
        ],
        "{calls:?}"
    );
    for call in &calls {
        let all = call.join(" ");
        for banned in [
            "DELETE",
            "PATCH",
            "PUT",
            "/labels",
            "assignees",
            "state=closed",
            "close",
        ] {
            assert!(!all.contains(banned), "{banned} in {call:?}");
        }
        assert!(call.first().map(String::as_str) == Some("api"), "{call:?}");
    }
    for post in &writes {
        let body = fields(post, "body").remove(0);
        assert!(body.contains(REMINDER_MARKER), "{body}");
        assert!(body.contains(GENERAL_MARKER), "{body}");
        assert!(body.contains("automated workflow"), "{body}");
        assert!(body.contains("4 days"), "{body}");
    }
    // #2 was never even looked at for reminders.
    assert!(!calls.iter().any(|c| path_of(c).contains("issues/2/")));
}

#[test]
fn a_reminder_is_due_again_after_three_days_less_an_hour() {
    // The last reminder was 3 days less 30 minutes ago: a daily run that starts a little early
    // must not skip the item for a whole day. Two days and 23 hours ago is not due yet.
    let due = NOW - 3 * DAY - 60;
    let early = NOW - 3 * DAY + 1800;
    let too_soon = NOW - 3 * DAY + 7200;
    for (last, expect) in [(due, 1), (early, 1), (too_soon, 0)] {
        let responder = format!(
            "{decision} printf '9\\t{created}\\n' ;;\n\
             {review} ;;\n{action} ;;\n{server} ;;\n\
             \"api --paginate repos/o/r/issues/9/comments --jq\"*) echo {last} ;;\n\
             \"api --method POST repos/o/r/issues/9/comments -f body=\"*) ;;",
            decision = list_call("needs:owner-decision"),
            review = list_call("needs:owner-review"),
            action = list_call("needs:owner-action"),
            server = list_call("needs:server-command"),
            created = NOW - 30 * DAY,
        );
        let fake = Fake::new(&responder);
        let now = NOW.to_string();
        ok(&fake.run("reminders.sh", &[], &[("ANTHOLOGY_BOARD_NOW", &now)]));
        assert_eq!(fake.writes().len(), expect, "last reminder at {last}");
    }
}

#[test]
fn an_item_that_is_not_yet_three_days_old_gets_nothing() {
    let responder = format!(
        "{decision} printf '9\\t{created}\\n' ;;\n{review} ;;\n{action} ;;\n{server} ;;",
        decision = list_call("needs:owner-decision"),
        review = list_call("needs:owner-review"),
        action = list_call("needs:owner-action"),
        server = list_call("needs:server-command"),
        created = NOW - 3 * DAY + 60,
    );
    let fake = Fake::new(&responder);
    let now = NOW.to_string();
    ok(&fake.run("reminders.sh", &[], &[("ANTHOLOGY_BOARD_NOW", &now)]));
    assert!(fake.writes().is_empty());
}

#[test]
fn a_failed_comment_is_reported_and_the_rest_still_get_theirs() {
    let responder = format!(
        "{decision} printf '1\\t{old}\\n2\\t{old}\\n' ;;\n{review} ;;\n{action} ;;\n{server} ;;\n\
         \"api --paginate repos/o/r/issues/\"*\"/comments --jq\"*) ;;\n\
         \"api --method POST repos/o/r/issues/1/comments\"*) echo locked >&2; exit 1 ;;\n\
         \"api --method POST repos/o/r/issues/2/comments\"*) ;;",
        decision = list_call("needs:owner-decision"),
        review = list_call("needs:owner-review"),
        action = list_call("needs:owner-action"),
        server = list_call("needs:server-command"),
        old = NOW - 10 * DAY,
    );
    let fake = Fake::new(&responder);
    let now = NOW.to_string();
    let out = fake.run("reminders.sh", &[], &[("ANTHOLOGY_BOARD_NOW", &now)]);
    assert!(!out.status.success());
    assert_eq!(fake.writes().len(), 2);
}

// ---------------------------------------------------------------------------------------------
// the workflow files
// ---------------------------------------------------------------------------------------------

const WORKFLOW_FILES: [&str; 4] = [
    "labels.yml",
    "server-command.yml",
    "release.yml",
    "reminders.yml",
];

const SCRIPT_FILES: [&str; 5] = [
    "deployment-steps.sh",
    "label-server-command.sh",
    "server-command-issue.sh",
    "release-comments.sh",
    "reminders.sh",
];

fn workflow(name: &str) -> Yaml {
    yaml::load_file(&format!("{WORKFLOWS}/{name}"))
}

fn workflow_text(name: &str) -> String {
    repo::read(&format!("{WORKFLOWS}/{name}"))
}

fn script_text(name: &str) -> String {
    repo::read(&format!("{SCRIPTS}/{name}"))
}

fn permissions(job: &Yaml) -> BTreeMap<String, String> {
    job["permissions"]
        .as_hash()
        .expect("a job sets permissions")
        .iter()
        .map(|(k, v)| {
            (
                k.as_str().unwrap().to_string(),
                v.as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn perms(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn jobs(wf: &Yaml) -> Vec<&Yaml> {
    wf["jobs"].as_hash().unwrap().values().collect()
}

fn steps_of(job: &Yaml) -> &[Yaml] {
    yaml::items(&job["steps"])
}

#[test]
fn the_plugin_ships_exactly_these_workflows_and_scripts() {
    let list = |rel: &str| -> BTreeSet<String> { repo::list_dir(rel).into_iter().collect() };
    assert_eq!(
        list(WORKFLOWS),
        WORKFLOW_FILES.iter().map(|s| (*s).to_string()).collect()
    );
    assert_eq!(
        list(SCRIPTS),
        SCRIPT_FILES.iter().map(|s| (*s).to_string()).collect()
    );
}

#[test]
fn each_job_asks_for_the_least_permission() {
    let read = ("contents", "read");
    let cases = [
        ("labels.yml", perms(&[read, ("pull-requests", "write")])),
        (
            "server-command.yml",
            perms(&[read, ("issues", "write"), ("pull-requests", "write")]),
        ),
        (
            "release.yml",
            perms(&[read, ("issues", "write"), ("pull-requests", "write")]),
        ),
        (
            "reminders.yml",
            perms(&[read, ("issues", "write"), ("pull-requests", "write")]),
        ),
    ];
    for (name, expected) in cases {
        let wf = workflow(name);
        // The workflow starts from no permission at all.
        assert!(wf["permissions"].as_hash().unwrap().is_empty(), "{name}");
        let all = jobs(&wf);
        assert_eq!(all.len(), 1, "{name}");
        assert_eq!(permissions(all[0]), expected, "{name}");
    }
}

#[test]
fn untrusted_text_reaches_the_shell_only_through_env() {
    for name in WORKFLOW_FILES {
        let wf = workflow(name);
        for job in jobs(&wf) {
            for step in steps_of(job) {
                if let Some(run) = step["run"].as_str() {
                    assert!(!run.contains("${{"), "{name}: ${{{{ }}}} in run: {run}");
                    // The script is the one the command installs.
                    let script = run
                        .split_whitespace()
                        .find_map(|w| w.strip_prefix(&format!("{INSTALLED_SCRIPTS}/")))
                        .unwrap_or_else(|| panic!("{name}: no installed script in {run}"));
                    assert!(SCRIPT_FILES.contains(&script), "{name}: {script}");
                }
            }
        }
        let text = workflow_text(name);
        for banned in [
            "github.head_ref",
            "pull_request.head",
            "head.ref",
            "head.sha",
        ] {
            assert!(
                !text
                    .lines()
                    .any(|l| !l.trim_start().starts_with('#') && l.contains(banned)),
                "{name}: {banned}"
            );
        }
    }
    // The PR title and body are passed as env values, and only there.
    let wf = workflow("server-command.yml");
    let env = &steps_of(jobs(&wf)[0])[1]["env"];
    assert_eq!(
        env["PR_TITLE"].as_str(),
        Some("${{ github.event.pull_request.title }}")
    );
    assert_eq!(
        env["PR_BODY"].as_str(),
        Some("${{ github.event.pull_request.body }}")
    );
    let wf = workflow("labels.yml");
    let env = &steps_of(jobs(&wf)[0])[1]["env"];
    assert_eq!(
        env["PR_BODY"].as_str(),
        Some("${{ github.event.pull_request.body }}")
    );
}

#[test]
fn pull_request_target_never_checks_out_the_pr() {
    for name in ["labels.yml", "server-command.yml"] {
        let wf = workflow(name);
        assert!(yaml::has(&wf["on"], "pull_request_target"), "{name}");
        assert!(!yaml::has(&wf["on"], "pull_request"), "{name}");
        for step in steps_of(jobs(&wf)[0]) {
            if step["uses"]
                .as_str()
                .is_some_and(|u| u.starts_with("actions/checkout@"))
            {
                for key in ["ref", "repository", "token"] {
                    assert!(
                        !yaml::has(&step["with"], key),
                        "{name}: checkout sets {key}"
                    );
                }
                assert_eq!(step["with"]["persist-credentials"].as_bool(), Some(false));
            }
        }
    }
}

#[test]
fn actions_are_pinned_to_a_commit() {
    for name in WORKFLOW_FILES {
        let wf = workflow(name);
        for job in jobs(&wf) {
            for step in steps_of(job) {
                if let Some(uses) = step["uses"].as_str() {
                    let (_, rev) = uses.split_once('@').expect(uses);
                    assert!(
                        rev.len() == 40 && rev.chars().all(|c| c.is_ascii_hexdigit()),
                        "{name}: {uses}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_triggers_are_the_ones_the_plan_names() {
    let types = |name: &str, event: &str| yaml::strings(&workflow(name)["on"][event]["types"]);
    assert_eq!(
        types("labels.yml", "pull_request_target"),
        ["opened", "edited", "reopened", "synchronize"]
    );
    assert_eq!(
        types("server-command.yml", "pull_request_target"),
        ["closed"]
    );

    // The release: a tag pushed by a person or a token, and a published release.
    let wf = workflow("release.yml");
    assert_eq!(yaml::strings(&wf["on"]["push"]["tags"]), ["*"]);
    assert_eq!(yaml::strings(&wf["on"]["release"]["types"]), ["published"]);
    let text = workflow_text("release.yml");
    assert!(
        text.contains("GITHUB_TOKEN"),
        "the default-token trap is named"
    );
    assert!(
        steps_of(jobs(&wf)[0])
            .iter()
            .any(|s| s["with"]["fetch-depth"].as_i64() == Some(0)),
        "the script needs the full history and the tags"
    );

    let wf = workflow("reminders.yml");
    assert_eq!(yaml::items(&wf["on"]["schedule"]).len(), 1);
    assert!(yaml::has(&wf["on"], "workflow_dispatch"));
    assert!(workflow_text("reminders.yml").contains("60 days"));

    // The job condition of the merge workflow: merged, and carrying the label.
    let wf = workflow("server-command.yml");
    let cond = jobs(&wf)[0]["if"].as_str().unwrap().to_string();
    assert!(
        cond.contains("merged == true") && cond.contains("needs:server-command"),
        "{cond}"
    );
}

// ---------------------------------------------------------------------------------------------
// the scripts as files
// ---------------------------------------------------------------------------------------------

#[test]
fn every_comment_a_script_writes_says_it_is_automated_and_carries_its_marker() {
    for name in [
        "server-command-issue.sh",
        "release-comments.sh",
        "reminders.sh",
    ] {
        let text = script_text(name);
        assert!(text.contains(GENERAL_MARKER), "{name}");
        assert!(text.contains("automated workflow"), "{name}");
    }
    assert!(script_text("reminders.sh").contains(REMINDER_MARKER));
}

#[test]
fn the_reminder_script_has_no_call_that_changes_state() {
    for line in script_text("reminders.sh").lines() {
        let code = line.trim_start();
        if code.starts_with('#') {
            continue;
        }
        for banned in [
            "DELETE",
            "PATCH",
            "PUT",
            "issue close",
            "issue edit",
            "pr close",
            "--add-label",
            "--remove-label",
        ] {
            assert!(!code.contains(banned), "{banned}: {code}");
        }
    }
}

#[test]
fn scripts_have_no_gh_call_that_reads_the_projects_scope() {
    // The default token has no project scope; every call here must work without it.
    for name in SCRIPT_FILES {
        let text = script_text(name);
        assert!(!text.contains("gh project"), "{name}");
        assert!(!text.contains("--add-project"), "{name}");
    }
}

#[test]
fn scripts_parse_in_bash_and_pass_shellcheck_when_it_is_installed() {
    for name in SCRIPT_FILES {
        let path = repo::path(&format!("{SCRIPTS}/{name}"));
        let out = Command::new(BASH).arg("-n").arg(&path).output().unwrap();
        assert!(out.status.success(), "{name}: {}", stderr(&out));
        let first = script_text(name);
        assert!(first.starts_with("#!/usr/bin/env bash\n"), "{name}");
    }
    // The pinned shellcheck image runs in CI (ci/jobs/shellcheck.sh); a local copy is used if there.
    if let Ok(out) = Command::new("shellcheck").arg("--version").output()
        && out.status.success()
    {
        let mut cmd = Command::new("shellcheck");
        cmd.args(["--shell=bash", "--external-sources"]);
        for name in SCRIPT_FILES {
            cmd.arg(repo::path(&format!("{SCRIPTS}/{name}")));
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "{}", stdout(&out));
    }
}
