//! `anthology tasks|stop-all|watch`: generalized task control for background work this session
//! started. Records live under the `tasks` key of `<config>/anthology/state.json`, scoped by the
//! folder a task was started in. Nothing here names a project, a tool or a client.
//!
//! `tasks` lists records; `stop-all [--task ID]` terminates only recorded pids in the same scope;
//! `watch --timeout DUR -- COMMAND [ARGS...]` runs one child and waits on it with a single deadline
//! timer (no polling loop), exiting 8 when the deadline fires.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use anthology_core::{Env, clock, state};
use anthology_pycompat::json::{self, COMPACT_SORTED, Int, Map, Value};

use super::Output;

const TASKS_KEY: &str = "tasks";
const TIMEOUT_EXIT: i32 = 8;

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

fn now() -> i64 {
    clock::now_epoch() as i64
}

/// Command flags: `--json`, `--task ID`, `--cwd DIR`, `--timeout DUR`, and a child after `--`.
struct Args {
    words: Vec<String>,
    json: bool,
    task: Option<String>,
    cwd: Option<PathBuf>,
    timeout: Option<String>,
    child: Vec<OsString>,
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let mut out = Args {
        words: Vec::new(),
        json: false,
        task: None,
        cwd: None,
        timeout: None,
        child: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let word = arg
            .to_str()
            .ok_or("arguments must be valid UTF-8")?
            .to_string();
        match word.as_str() {
            "--" => {
                out.child.extend(it.cloned());
                break;
            }
            "--json" => out.json = true,
            "--task" => out.task = Some(next(&mut it, "--task")?),
            "--cwd" => out.cwd = Some(PathBuf::from(next(&mut it, "--cwd")?)),
            "--timeout" => out.timeout = Some(next(&mut it, "--timeout")?),
            other if other.starts_with("--task=") => out.task = Some(other[7..].to_string()),
            other if other.starts_with("--cwd=") => out.cwd = Some(PathBuf::from(&other[6..])),
            other if other.starts_with("--timeout=") => out.timeout = Some(other[10..].to_string()),
            other => out.words.push(other.to_string()),
        }
    }
    Ok(out)
}

fn next<'a>(it: &mut impl Iterator<Item = &'a OsString>, flag: &str) -> Result<String, String> {
    it.next()
        .and_then(|v| v.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{flag} needs a value"))
}

fn scope(cwd: &Path) -> String {
    cwd.to_string_lossy().into_owned()
}

fn in_scope(record: &Map, cwd: &Path) -> bool {
    let Some(saved) = record.get("cwd").and_then(Value::as_str) else {
        return false;
    };
    let here = scope(cwd);
    saved == here || saved.starts_with(&format!("{here}/"))
}

fn records(env: &Env) -> Vec<Map> {
    state::read(env)
        .get(TASKS_KEY)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.clone().into_object())
                .collect()
        })
        .unwrap_or_default()
}

fn save(env: &Env, items: Vec<Map>) -> Result<(), String> {
    state::write(
        env,
        vec![(
            TASKS_KEY.to_string(),
            Value::Array(items.into_iter().map(Value::Object).collect()),
        )],
    )
    .map_err(|e| e.py_str())
}

fn id(record: &Map) -> Option<&str> {
    record.get("id").and_then(Value::as_str)
}

fn set_status(record: &mut Map, status: &str) {
    record.insert("status".to_string(), Value::Str(status.to_string()));
    record.insert("updated".to_string(), Value::Int(Int::Small(now())));
}

fn list(args: Args, env: &Env, cwd: &Path) -> Output {
    let items: Vec<Map> = records(env)
        .into_iter()
        .filter(|r| in_scope(r, cwd))
        .collect();
    if args.json {
        let value = Value::Array(items.into_iter().map(Value::Object).collect());
        return say(json::dumps(&value, &COMPACT_SORTED));
    }
    let mut lines = Vec::new();
    for r in items {
        let field = |key: &str| r.get(key).and_then(Value::as_str).unwrap_or("-");
        lines.push(format!(
            "{}\t{}\t{}\t{}",
            field("id"),
            field("status"),
            field("owner"),
            field("output")
        ));
    }
    say(lines.join("\n"))
}

fn stop_all(args: Args, env: &Env, cwd: &Path) -> Output {
    let mut items = records(env);
    let mut stopped = Vec::new();
    let mut failed = Vec::new();
    for record in &mut items {
        if !in_scope(record, cwd) || id(record).is_none() {
            continue;
        }
        if args
            .task
            .as_deref()
            .is_some_and(|wanted| id(record) != Some(wanted))
        {
            continue;
        }
        if record.get("status").and_then(Value::as_str) != Some("running") {
            continue;
        }
        let Some(pid) = record.get("pid").and_then(Value::as_i64) else {
            continue;
        };
        if pid <= 1 || pid == std::process::id() as i64 {
            failed.push(format!("refused pid {pid}"));
            continue;
        }
        let ok = Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            stopped.push(format!("stopped {} ({pid})", id(record).unwrap()));
            set_status(record, "stopped");
        } else {
            failed.push(format!("could not stop {} ({pid})", id(record).unwrap()));
        }
    }
    if let Err(e) = save(env, items) {
        return fail(&format!("cannot save tasks: {e}"));
    }
    let mut lines = stopped;
    lines.extend(failed);
    let code = if lines
        .iter()
        .any(|l| l.starts_with("could") || l.starts_with("refused"))
    {
        1
    } else {
        0
    };
    Output {
        stdout: format!("{}\n", lines.join("\n")).into_bytes(),
        stderr: Vec::new(),
        code,
    }
}

fn parse_timeout(word: &str) -> Result<Duration, String> {
    let (value, multiplier) = if let Some(n) = word.strip_suffix('s') {
        (n, 1)
    } else if let Some(n) = word.strip_suffix('m') {
        (n, 60)
    } else if let Some(n) = word.strip_suffix('h') {
        (n, 3600)
    } else {
        (word, 1)
    };
    let n: u64 = value
        .parse()
        .map_err(|_| format!("not a duration: {word}"))?;
    Ok(Duration::from_secs(n.saturating_mul(multiplier)))
}

fn watch(args: Args) -> Output {
    if args.child.is_empty() {
        return Output::usage("watch needs -- COMMAND [ARGS...]");
    }
    let limit = match args.timeout.as_deref() {
        Some(value) => match parse_timeout(value) {
            Ok(d) => d,
            Err(e) => return Output::usage(&e),
        },
        None => Duration::from_secs(1800),
    };
    let mut child = match Command::new(&args.child[0])
        .args(&args.child[1..])
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return fail(&format!("cannot start watch command: {e}")),
    };
    let pid = child.id() as i64;
    let timed_out = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&timed_out);
    let watchdog = thread::spawn(move || {
        thread::sleep(limit);
        let alive = Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            return;
        }
        flag.store(true, Ordering::SeqCst);
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
    let code = match child.wait() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            let _ = watchdog.join();
            return fail(&format!("watch wait failed: {e}"));
        }
    };
    let was_timeout = timed_out.load(Ordering::SeqCst);
    let _ = watchdog.join();
    Output {
        code: if was_timeout { TIMEOUT_EXIT } else { code },
        ..Output::default()
    }
}

/// Runs `anthology tasks|stop-all|watch`; `args` are the arguments after the command name.
pub fn run(args: &[OsString], _stdin: &mut dyn Read) -> Output {
    run_with(args, &Env::from_process())
}

fn run_with(args: &[OsString], env: &Env) -> Output {
    let parsed = match parse(args) {
        Ok(p) => p,
        Err(e) => return Output::usage(&e),
    };
    let cwd = parsed
        .cwd
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    match parsed.words.first().map(String::as_str) {
        Some("tasks") if parsed.words.len() == 1 => list(parsed, env, &cwd),
        Some("stop-all") if parsed.words.len() == 1 => stop_all(parsed, env, &cwd),
        Some("watch") if parsed.words.len() == 1 => watch(parsed),
        Some(other) => Output::usage(&format!("unknown task command: {other}")),
        None => Output::usage("tasks needs list, stop-all or watch"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_bounded_seconds() {
        assert_eq!(parse_timeout("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_timeout("2m").unwrap(), Duration::from_secs(120));
        assert_eq!(parse_timeout("1h").unwrap(), Duration::from_secs(3600));
        assert!(parse_timeout("soon").is_err());
    }

    #[test]
    fn records_are_scoped_by_folder() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::default().with_os("HOME", dir.path());
        let mut record = Map::new();
        record.insert("id".into(), Value::Str("a".into()));
        record.insert("status".into(), Value::Str("running".into()));
        record.insert("cwd".into(), Value::Str(scope(Path::new("/w/repo"))));
        save(&env, vec![record]).unwrap();
        assert_eq!(records(&env).len(), 1);
        assert!(records(&env)[0].get("id").and_then(Value::as_str) == Some("a"));
    }

    #[test]
    fn stop_all_never_touches_another_scope() {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::default().with_os("HOME", dir.path());
        let mut record = Map::new();
        record.insert("id".into(), Value::Str("other".into()));
        record.insert("status".into(), Value::Str("running".into()));
        record.insert("cwd".into(), Value::Str("/somewhere/else".into()));
        record.insert("pid".into(), Value::Int(Int::Small(999_999)));
        save(&env, vec![record]).unwrap();
        let args = Args {
            words: vec!["stop-all".into()],
            json: false,
            task: None,
            cwd: Some(PathBuf::from("/w/repo")),
            timeout: None,
            child: Vec::new(),
        };
        let out = stop_all(args, &env, Path::new("/w/repo"));
        assert_eq!(out.code, 0);
        assert_eq!(
            records(&env)[0].get("status").and_then(Value::as_str),
            Some("running")
        );
    }
}
