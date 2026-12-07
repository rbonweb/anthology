//! `anthology inbox add|list|answer|close|seen|hook`: the owner inbox, one Markdown file per item
//! under `<repo>/.anthology/inbox/` (`anthology_runtime::inbox`, `docs/inbox.md`).
//!
//! The repo is the `git rev-parse --show-toplevel` of `--cwd` (default: the current folder);
//! outside a repo it is that folder. Exit 0 is done, 1 an error (an unknown id, text that looks
//! like a secret, a file that cannot be written), 2 a usage error. `hook [--start]` is what the
//! SessionStart and prompt hooks run: it prints the context for the lead (answers not yet seen
//! and, with `--start`, the open count) and always exits 0. It speaks only for a repo approved in
//! `/anthology:setup`, because a repo you cloned could ship an inbox of its own.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anthology_core::git::RealGit;
use anthology_core::{Env, clock};
use anthology_memory::repo::repo_root;
use anthology_pycompat::json::{self, COMPACT_SORTED, Int, Map, Value};
use anthology_runtime::inbox::item::{Item, Kind, MAX_TEXT, Needed, Status};
use anthology_runtime::inbox::store::{Inbox, NewItem, Pick, Reply};
use anthology_runtime::{inbox, project};

use super::Output;

/// Runs `anthology inbox …`; `args` are the arguments after `inbox`.
pub fn run(args: &[OsString], stdin: &mut dyn Read) -> Output {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    run_with(args, stdin, &Env::from_process(), &cwd, now())
}

fn now() -> i64 {
    clock::now_epoch() as i64
}

fn fail(message: &str) -> Output {
    Output {
        stderr: format!("anthology: {message}\n").into_bytes(),
        code: 1,
        ..Output::default()
    }
}

fn say(text: String) -> Output {
    Output {
        stdout: format!("{text}\n").into_bytes(),
        ..Output::default()
    }
}

/// The words after the subcommand, with `--cwd` taken out and each flag's value looked up.
struct Args {
    words: Vec<String>,
    cwd: Option<PathBuf>,
}

fn words(args: &[OsString]) -> Result<Args, String> {
    let mut words = Vec::new();
    let mut cwd = None;
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let arg = arg
            .to_str()
            .ok_or("arguments must be valid UTF-8")?
            .to_string();
        if arg == "--cwd" {
            let value = it.next().ok_or("--cwd needs a folder")?;
            cwd = Some(PathBuf::from(value));
        } else if let Some(value) = arg.strip_prefix("--cwd=") {
            cwd = Some(PathBuf::from(value));
        } else {
            words.push(arg);
        }
    }
    Ok(Args { words, cwd })
}

/// A flag parser: `--name value` pairs and bare switches, in any order.
struct Flags<'a> {
    rest: &'a [String],
    at: usize,
}

impl<'a> Flags<'a> {
    fn flag(&mut self) -> Option<&'a str> {
        let word = self.rest.get(self.at)?;
        self.at += 1;
        Some(word.as_str())
    }

    fn value(&mut self, flag: &str) -> Result<String, String> {
        self.flag()
            .map(str::to_string)
            .ok_or_else(|| format!("{flag} needs a value"))
    }
}

fn repo_of(env: &Env, cwd: &Path) -> PathBuf {
    let git = RealGit::with_timeout(Duration::from_secs(5));
    repo_root(cwd, env, &git).unwrap_or_else(|| cwd.to_path_buf())
}

fn parse_id(word: &str) -> Result<u32, String> {
    word.strip_prefix('#')
        .unwrap_or(word)
        .parse()
        .map_err(|_| format!("not an item number: {word}"))
}

fn run_with(args: &[OsString], stdin: &mut dyn Read, env: &Env, cwd: &Path, now: i64) -> Output {
    let parsed = match words(args) {
        Ok(p) => p,
        Err(e) => return Output::usage(&e),
    };
    let Some((sub, rest)) = parsed.words.split_first() else {
        return Output::usage("inbox needs one of: add, list, answer, close, seen");
    };
    let cwd = match parsed.cwd {
        Some(dir) => std::path::absolute(&dir).unwrap_or(dir),
        None => cwd.to_path_buf(),
    };
    let flags = Flags { rest, at: 0 };
    let result = match sub.as_str() {
        "add" => add(flags, stdin, &Inbox::at(&repo_of(env, &cwd)), now),
        "list" => list(flags, &Inbox::at(&repo_of(env, &cwd))),
        "answer" => answer(rest, &Inbox::at(&repo_of(env, &cwd)), now),
        "close" => one_id(rest, "close", |id| {
            Inbox::at(&repo_of(env, &cwd)).close(id).map(|_| ())
        }),
        "seen" => one_id(rest, "seen", |id| {
            Inbox::at(&repo_of(env, &cwd)).seen(id).map(|_| ())
        }),
        "hook" => return hook(flags, env, &cwd),
        other => return Output::usage(&format!("unknown command: inbox {other}")),
    };
    match result {
        Ok(out) => out,
        Err(Failure::Usage(m)) => Output::usage(&m),
        Err(Failure::Run(m)) => fail(&m),
    }
}

enum Failure {
    Usage(String),
    Run(String),
}

impl From<String> for Failure {
    fn from(m: String) -> Failure {
        Failure::Usage(m)
    }
}

impl From<&str> for Failure {
    fn from(m: &str) -> Failure {
        Failure::Usage(m.to_string())
    }
}

fn run_err(m: String) -> Failure {
    Failure::Run(m)
}

fn read_detail(path: &str, stdin: &mut dyn Read) -> Result<String, Failure> {
    let cap = (MAX_TEXT * 4 + 1) as u64;
    let mut bytes = Vec::new();
    let read = if path == "-" {
        stdin.take(cap).read_to_end(&mut bytes)
    } else {
        std::fs::File::open(path).and_then(|f| f.take(cap).read_to_end(&mut bytes))
    };
    read.map_err(|e| run_err(format!("cannot read {path}: {e}")))?;
    String::from_utf8(bytes).map_err(|_| run_err(format!("{path} is not UTF-8 text")))
}

fn add(
    mut flags: Flags<'_>,
    stdin: &mut dyn Read,
    inbox: &Inbox,
    now: i64,
) -> Result<Output, Failure> {
    let mut new = NewItem::default();
    let (mut kind, mut title, mut detail, mut detail_file) = (None, None, None, None);
    while let Some(flag) = flags.flag() {
        match flag {
            "--kind" => {
                let v = flags.value(flag)?;
                kind = Some(Kind::parse(&v).ok_or(format!("unknown kind: {v}"))?);
            }
            "--title" => title = Some(flags.value(flag)?),
            "--detail" => detail = Some(flags.value(flag)?),
            "--detail-file" => detail_file = Some(flags.value(flag)?),
            "--option" => new.options.push(flags.value(flag)?),
            "--recommended" => {
                let v = flags.value(flag)?;
                new.recommended = Some(
                    v.parse()
                        .map_err(|_| format!("--recommended is not a number: {v}"))?,
                );
            }
            "--command" => new.command = Some(flags.value(flag)?),
            "--needed" => {
                let v = flags.value(flag)?;
                new.needed = Some(Needed::parse(&v).ok_or(format!("unknown --needed: {v}"))?);
            }
            other => return Err(format!("unknown option: {other}").into()),
        }
    }
    new.kind = kind.ok_or("add needs --kind question|task|blocker")?;
    new.title = title.ok_or("add needs --title")?;
    new.detail = match (detail, detail_file) {
        (Some(_), Some(_)) => {
            return Err("use --detail or --detail-file, not both".to_string().into());
        }
        (Some(text), None) => text,
        (None, Some(path)) => read_detail(&path, stdin)?,
        (None, None) => String::new(),
    };
    let added = inbox.add(&new, now).map_err(run_err)?;
    let mut o = Map::new();
    o.insert("id".into(), Value::Int(Int::Small(i64::from(added.id))));
    o.insert("path".into(), Value::Str(added.path.display().to_string()));
    Ok(say(json::dumps(&Value::Object(o), &COMPACT_SORTED)))
}

fn text_or_null(s: Option<&str>) -> Value {
    s.map_or(Value::Null, |s| Value::Str(s.to_string()))
}

fn item_json(item: &Item, path: &Path) -> Value {
    let int = |n: u32| Value::Int(Int::Small(i64::from(n)));
    let mut o = Map::new();
    o.insert("id".into(), int(item.id));
    o.insert("kind".into(), Value::Str(item.kind.as_str().into()));
    o.insert("status".into(), Value::Str(item.status.as_str().into()));
    o.insert("created".into(), Value::Str(item.created.clone()));
    o.insert(
        "recommended".into(),
        item.recommended.map_or(Value::Null, int),
    );
    o.insert("seen".into(), Value::Bool(item.seen));
    o.insert(
        "needed".into(),
        text_or_null(item.needed.map(Needed::as_str)),
    );
    o.insert("title".into(), Value::Str(item.title.clone()));
    o.insert("detail".into(), Value::Str(item.detail.clone()));
    o.insert(
        "options".into(),
        Value::Array(item.options.iter().map(|s| Value::Str(s.clone())).collect()),
    );
    o.insert("command".into(), text_or_null(item.command.as_deref()));
    o.insert(
        "answer".into(),
        match &item.answer {
            None => Value::Null,
            Some(a) => {
                let mut m = Map::new();
                m.insert("choice".into(), text_or_null(a.choice.as_deref()));
                m.insert("text".into(), text_or_null(a.text.as_deref()));
                m.insert("done".into(), a.done.map_or(Value::Null, Value::Bool));
                m.insert("answered".into(), Value::Str(a.answered.clone()));
                Value::Object(m)
            }
        },
    );
    o.insert("path".into(), Value::Str(path.display().to_string()));
    Value::Object(o)
}

fn list(mut flags: Flags<'_>, inbox: &Inbox) -> Result<Output, Failure> {
    let mut show: Option<Status> = Some(Status::Open);
    let mut as_json = false;
    while let Some(flag) = flags.flag() {
        match flag {
            "--open" => show = Some(Status::Open),
            "--answered" => show = Some(Status::Answered),
            "--all" => show = None,
            "--json" => as_json = true,
            other => return Err(format!("unknown option: {other}").into()),
        }
    }
    let listing = inbox.list();
    let shown: Vec<_> = listing
        .items
        .iter()
        .filter(|e| show.is_none_or(|s| e.item.status == s))
        .collect();
    let mut out = if as_json {
        let all = shown.iter().map(|e| item_json(&e.item, &e.path)).collect();
        say(json::dumps(&Value::Array(all), &COMPACT_SORTED))
    } else {
        let mut text = String::new();
        for e in &shown {
            let it = &e.item;
            text.push_str(&format!("#{} {}: {}", it.id, it.kind.as_str(), it.title));
            if it.status != Status::Open {
                text.push_str(&format!(" [{}]", it.status.as_str()));
            }
            text.push('\n');
        }
        Output {
            stdout: text.into_bytes(),
            ..Output::default()
        }
    };
    if listing.skipped > 0 {
        out.stderr = format!(
            "anthology: skipped {} unreadable inbox file(s)\n",
            listing.skipped
        )
        .into_bytes();
    }
    Ok(out)
}

fn answer(rest: &[String], inbox: &Inbox, now: i64) -> Result<Output, Failure> {
    let (id, rest) = rest.split_first().ok_or("answer needs an item number")?;
    let id = parse_id(id)?;
    let mut flags = Flags { rest, at: 0 };
    let mut pick: Option<Pick> = None;
    let mut note = None;
    let mut set = |p: Pick| -> Result<(), Failure> {
        if pick.replace(p).is_some() {
            return Err(
                "give one of --choice, --other, --done, --not-done, --access-granted, --skip"
                    .to_string()
                    .into(),
            );
        }
        Ok(())
    };
    while let Some(flag) = flags.flag() {
        match flag {
            "--choice" => {
                let v = flags.value(flag)?;
                set(Pick::Choice(
                    v.parse()
                        .map_err(|_| format!("--choice is not a number: {v}"))?,
                ))?;
            }
            "--other" => set(Pick::Other(flags.value(flag)?))?,
            "--done" => set(Pick::Done(true))?,
            "--not-done" => set(Pick::Done(false))?,
            "--access-granted" => set(Pick::AccessGranted)?,
            "--skip" => set(Pick::Skip)?,
            "--note" => note = Some(flags.value(flag)?),
            other => return Err(format!("unknown option: {other}").into()),
        }
    }
    let pick = pick
        .ok_or("answer needs --choice, --other, --done, --not-done, --access-granted or --skip")?;
    inbox
        .answer(id, &Reply { pick, note }, now)
        .map_err(run_err)?;
    Ok(Output::default())
}

fn one_id(
    rest: &[String],
    name: &str,
    act: impl FnOnce(u32) -> Result<(), String>,
) -> Result<Output, Failure> {
    let [id] = rest else {
        return Err(format!("{name} needs one item number").into());
    };
    act(parse_id(id)?).map_err(run_err)?;
    Ok(Output::default())
}

/// The hook: always exit 0, and nothing on any failure.
fn hook(mut flags: Flags<'_>, env: &Env, cwd: &Path) -> Output {
    let mut start = false;
    while let Some(flag) = flags.flag() {
        match flag {
            "--start" => start = true,
            other => return Output::usage(&format!("unknown option: {other}")),
        }
    }
    let text = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let root = repo_of(env, cwd);
        let inbox = Inbox::at(&root);
        if !inbox.exists() || !project::repo_approved(env, cwd) {
            return String::new();
        }
        inbox::notice(&inbox, start)
    }))
    .unwrap_or_default();
    if text.is_empty() {
        Output::default()
    } else {
        say(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anthology_testkit::mem::{MemCase, needs_git};

    const T0: i64 = 1_796_637_600;

    fn go(dir: &Path, env: &Env, args: &[&str]) -> (i32, String, String) {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let out = run_with(&args, &mut std::io::empty(), env, dir, T0);
        (
            out.code,
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    }

    fn plain() -> (tempfile::TempDir, Env) {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::default().with_os("HOME", dir.path());
        (dir, env)
    }

    #[test]
    fn add_prints_one_json_line_and_list_shows_the_open_item() {
        let (d, env) = plain();
        let (code, out, err) = go(
            d.path(),
            &env,
            &[
                "add",
                "--kind",
                "task",
                "--title",
                "Merge PR 12",
                "--command",
                "git pull",
            ],
        );
        assert_eq!((code, err.as_str()), (0, ""));
        let v = json::loads(out.trim_end()).unwrap();
        assert_eq!(out.matches('\n').count(), 1);
        assert_eq!(
            v.as_object().unwrap().get("id").and_then(Value::as_i64),
            Some(1)
        );
        let path = v
            .as_object()
            .unwrap()
            .get("path")
            .and_then(Value::as_str)
            .unwrap();
        assert!(
            Path::new(path).ends_with(".anthology/inbox/0001-merge-pr-12.md"),
            "{path}"
        );
        assert!(Path::new(path).is_file());
        assert_eq!(go(d.path(), &env, &["list"]).1, "#1 task: Merge PR 12\n");
        assert_eq!(
            go(d.path(), &env, &["list", "--open"]).1,
            "#1 task: Merge PR 12\n"
        );
    }

    #[test]
    fn answer_close_and_seen_change_the_status() {
        let (d, env) = plain();
        go(
            d.path(),
            &env,
            &[
                "add",
                "--kind",
                "question",
                "--title",
                "Which?",
                "--option",
                "A",
                "--option",
                "B",
                "--recommended",
                "2",
            ],
        );
        go(
            d.path(),
            &env,
            &["add", "--kind", "task", "--title", "Do it"],
        );
        assert_eq!(
            go(
                d.path(),
                &env,
                &["answer", "1", "--choice", "2", "--note", "ok"]
            )
            .0,
            0
        );
        assert_eq!(go(d.path(), &env, &["list"]).1, "#2 task: Do it\n");
        assert_eq!(
            go(d.path(), &env, &["list", "--answered"]).1,
            "#1 question: Which? [answered]\n"
        );
        assert_eq!(go(d.path(), &env, &["seen", "#1"]).0, 0);
        assert_eq!(go(d.path(), &env, &["close", "2"]).0, 0);
        let all = go(d.path(), &env, &["list", "--all"]).1;
        assert_eq!(
            all,
            "#1 question: Which? [answered]\n#2 task: Do it [closed]\n"
        );
        let (_, json_out, _) = go(d.path(), &env, &["list", "--all", "--json"]);
        let v = json::loads(json_out.trim_end()).unwrap();
        let items = v.as_array().unwrap();
        assert_eq!(items.len(), 2);
        let first = items[0].as_object().unwrap();
        assert_eq!(
            first.get("status").and_then(Value::as_str),
            Some("answered")
        );
        assert_eq!(first.get("seen").and_then(Value::as_bool), Some(true));
        assert_eq!(first.get("recommended").and_then(Value::as_i64), Some(2));
        let answer = first.get("answer").and_then(Value::as_object).unwrap();
        assert_eq!(answer.get("choice").and_then(Value::as_str), Some("2"));
        assert_eq!(answer.get("text").and_then(Value::as_str), Some("ok"));
    }

    #[test]
    fn errors_exit_1_and_usage_mistakes_exit_2() {
        let (d, env) = plain();
        let code = |args: &[&str]| go(d.path(), &env, args).0;
        // an error: unknown id, secret, bad answer for the kind
        assert_eq!(code(&["close", "9"]), 1);
        assert_eq!(code(&["seen", "9"]), 1);
        assert_eq!(code(&["answer", "9", "--skip"]), 1);
        let secret = ["ghp", "_", &"a1B2c3D4e5".repeat(4)].concat();
        let (c, _, err) = go(
            d.path(),
            &env,
            &["add", "--kind", "task", "--title", "x", "--detail", &secret],
        );
        assert_eq!(c, 1);
        assert!(
            err.contains("variable or file") && !err.contains(&secret),
            "{err}"
        );
        assert_eq!(code(&["add", "--kind", "task", "--title", "Do"]), 0);
        assert_eq!(code(&["answer", "1", "--choice", "1"]), 1);
        // usage
        assert_eq!(code(&[]), 2);
        assert_eq!(code(&["nope"]), 2);
        assert_eq!(code(&["add", "--kind", "task"]), 2);
        assert_eq!(code(&["add", "--title", "t"]), 2);
        assert_eq!(code(&["add", "--kind", "odd", "--title", "t"]), 2);
        assert_eq!(
            code(&["add", "--kind", "task", "--title", "t", "--bogus"]),
            2
        );
        assert_eq!(
            code(&[
                "add",
                "--kind",
                "task",
                "--title",
                "t",
                "--detail",
                "a",
                "--detail-file",
                "b"
            ]),
            2
        );
        assert_eq!(code(&["answer", "1"]), 2);
        assert_eq!(code(&["answer", "1", "--done", "--skip"]), 2);
        assert_eq!(code(&["answer", "x", "--done"]), 2);
        assert_eq!(code(&["answer"]), 2);
        assert_eq!(code(&["close"]), 2);
        assert_eq!(code(&["list", "--bogus"]), 2);
    }

    #[test]
    fn the_detail_comes_from_a_file_or_stdin_and_cwd_picks_the_folder() {
        let (d, env) = plain();
        let file = d.path().join("why.txt");
        std::fs::write(&file, "Because of the file.").unwrap();
        let work = tempfile::tempdir().unwrap();
        let cwd = work.path().to_str().unwrap();
        let (c, ..) = go(
            d.path(),
            &env,
            &[
                "add",
                "--cwd",
                cwd,
                "--kind",
                "task",
                "--title",
                "From file",
                "--detail-file",
                file.to_str().unwrap(),
            ],
        );
        assert_eq!(c, 0);
        let args: Vec<OsString> = [
            "add",
            "--kind",
            "task",
            "--title",
            "From stdin",
            "--detail-file",
            "-",
            "--cwd",
            cwd,
        ]
        .iter()
        .map(OsString::from)
        .collect();
        let out = run_with(&args, &mut &b"Piped text."[..], &env, d.path(), T0);
        assert_eq!(out.code, 0);
        // nothing was written beside the process folder
        assert!(!d.path().join(".anthology").exists());
        let (_, json_out, _) = go(d.path(), &env, &["list", "--json", &format!("--cwd={cwd}")]);
        assert!(
            json_out.contains("Because of the file.") && json_out.contains("Piped text."),
            "{json_out}"
        );
    }

    #[test]
    fn the_hook_says_nothing_for_a_folder_that_is_not_an_approved_repo() {
        let (d, env) = plain();
        go(d.path(), &env, &["add", "--kind", "task", "--title", "Do"]);
        go(
            d.path(),
            &env,
            &["add", "--kind", "task", "--title", "Do too"],
        );
        go(d.path(), &env, &["answer", "1", "--done"]);
        for args in [&["hook"][..], &["hook", "--start"]] {
            let (code, out, err) = go(d.path(), &env, args);
            assert_eq!((code, out.as_str(), err.as_str()), (0, "", ""));
        }
        // the item is still unseen
        assert!(
            !go(d.path(), &env, &["list", "--answered", "--json"])
                .1
                .contains("\"seen\":true")
        );
        assert_eq!(go(d.path(), &env, &["hook", "--bogus"]).0, 2);
    }

    #[test]
    fn the_hook_tells_an_approved_repo_once() {
        if !needs_git() {
            return;
        }
        let m = MemCase::new();
        let repo = m.make_repo("app", Some("https://example.invalid/acme/app.git"));
        anthology_memory::approve::approve(&repo, &m.env, &RealGit).expect("approve");
        go(&repo, &m.env, &["add", "--kind", "task", "--title", "Do"]);
        go(&repo, &m.env, &["add", "--kind", "task", "--title", "Wait"]);
        go(
            &repo,
            &m.env,
            &["answer", "1", "--done", "--note", "all good"],
        );
        let (code, out, _) = go(&repo, &m.env, &["hook", "--start"]);
        assert_eq!(code, 0);
        assert_eq!(
            out,
            "Owner answered inbox item 1 (task \"Do\"): done | note: all good\nInbox: 1 open item(s) need the owner\n"
        );
        assert_eq!(go(&repo, &m.env, &["hook"]).1, "");
        assert_eq!(
            go(&repo, &m.env, &["hook", "--start"]).1,
            "Inbox: 1 open item(s) need the owner\n"
        );
        // a subfolder finds the same inbox
        let sub = repo.join("sub");
        std::fs::create_dir(&sub).unwrap();
        assert_eq!(go(&sub, &m.env, &["list"]).1, "#2 task: Wait\n");
    }
}
