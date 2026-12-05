//! The record of a worker's process group on disk, and the sweep of records whose run is gone.
//!
//! A run that ends in an orderly way, or is stopped by a signal the caller catches, ends its own
//! worker group. A helper killed by `SIGKILL` cannot, and no handler can catch that: the worker
//! and everything it started would run on. So each run writes `<run_dir>/worker.pgid`, and the
//! next helper start calls [`sweep_stale`], which ends the groups of records whose helper is gone.
//!
//! The record is one line. The worker itself writes its group, as the only number on the line,
//! before it runs its program (`sys::announce_group`): the record exists from the first moment
//! the worker exists. The helper then replaces it with
//! `<pgid> <worker start> <helper pid> <helper start>` (starts in seconds since the epoch). A
//! group is ended only when the process that leads it started at the recorded time, so a number
//! that the system has given to another process since is never signaled.

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anthology_core::{Env, fsx, sys};

use crate::config;

/// The file in a run folder that records the worker's group.
pub const RECORD: &str = "worker.pgid";

/// Two start times that differ by no more than this many seconds are the same moment: `ps`
/// counts whole seconds.
const START_TOLERANCE: u64 = 2;

/// How long a record that holds only a group (the helper has not finished writing it) is left
/// alone: its helper is most likely still starting the worker.
const BARE_GRACE: Duration = Duration::from_secs(10);

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `[[dd-]hh:]mm:ss`, as `ps -o etime` prints it, in seconds.
fn parse_etime(s: &str) -> Option<u64> {
    let s = s.trim();
    let (days, rest) = match s.split_once('-') {
        Some((d, r)) => (d.parse::<u64>().ok()?, r),
        None => (0, s),
    };
    let mut secs = 0u64;
    for part in rest.split(':') {
        secs = secs * 60 + part.parse::<u64>().ok()?;
    }
    Some(days * 86_400 + secs)
}

/// The start time from `/proc` (Linux): `starttime` of the process in clock ticks since boot (100
/// a second on every mainstream kernel), and the uptime.
fn proc_start(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The name in parentheses may hold spaces and parentheses: count from the last one.
    let after = stat.rsplit_once(')')?.1;
    let ticks: f64 = after.split_whitespace().nth(19)?.parse().ok()?;
    let uptime: f64 = fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let age = (uptime - ticks / 100.0).max(0.0);
    Some(now_epoch().saturating_sub(age.round() as u64))
}

/// The start time from `ps` (macOS, and where `/proc` is not mounted).
fn ps_start(pid: u32) -> Option<u64> {
    for ps in ["/bin/ps", "/usr/bin/ps"] {
        let Ok(out) = Command::new(ps)
            .args(["-o", "etime=", "-p", &pid.to_string()])
            .env_clear()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        return parse_etime(&text).map(|elapsed| now_epoch().saturating_sub(elapsed));
    }
    None
}

/// When process `pid` started, in seconds since the epoch; `None` when there is no such process
/// (a zombie still counts as one) or its start time cannot be read.
pub fn process_start_epoch(pid: u32) -> Option<u64> {
    if Path::new(&format!("/proc/{pid}/stat")).exists() {
        proc_start(pid)
    } else {
        ps_start(pid)
    }
}

/// One process, as far as ending a worker's tree needs.
struct Proc {
    pid: u32,
    ppid: u32,
    pgid: u32,
    /// The session: its id on Linux, an opaque token from `ps` elsewhere. Equal means the same.
    sess: String,
}

fn proc_table_linux() -> Option<Vec<Proc>> {
    let dir = fs::read_dir("/proc").ok()?;
    let mut table = Vec::new();
    for entry in dir.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|n| n.parse::<u32>().ok())
        else {
            continue;
        };
        let Ok(stat) = fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some((_, after)) = stat.rsplit_once(')') else {
            continue;
        };
        // After the name: state, parent, group, session.
        let mut f = after.split_whitespace().skip(1);
        let (Some(ppid), Some(pgid), Some(sess)) = (f.next(), f.next(), f.next()) else {
            continue;
        };
        let (Ok(ppid), Ok(pgid)) = (ppid.parse(), pgid.parse()) else {
            continue;
        };
        table.push(Proc {
            pid,
            ppid,
            pgid,
            sess: sess.to_string(),
        });
    }
    Some(table)
}

fn proc_table_ps() -> Vec<Proc> {
    for ps in ["/bin/ps", "/usr/bin/ps"] {
        let Ok(out) = Command::new(ps)
            .args(["-A", "-o", "pid=,ppid=,pgid=,sess="])
            .env_clear()
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            continue;
        };
        let text = String::from_utf8_lossy(&out.stdout);
        return text
            .lines()
            .filter_map(|line| {
                let mut f = line.split_whitespace();
                Some(Proc {
                    pid: f.next()?.parse().ok()?,
                    ppid: f.next()?.parse().ok()?,
                    pgid: f.next()?.parse().ok()?,
                    sess: f.next()?.to_string(),
                })
            })
            .collect();
    }
    Vec::new()
}

/// The process groups, other than the one `root` leads, that hold a process of `root`'s tree: a
/// child of `root` at any depth, or a process in `root`'s session (a worker is a session leader,
/// so that is everything it started that has not left the session). Claude Code's Bash tool puts
/// each shell in a group of its own, so killing `root`'s group alone leaves a `sleep` running
/// (measured on Claude Code 2.1.332). Call it before the kill: afterwards the children belong to
/// no one.
pub fn groups_below(root: u32) -> Vec<u32> {
    let table = proc_table_linux().unwrap_or_else(proc_table_ps);
    let Some(me) = table.iter().find(|p| p.pid == root) else {
        return Vec::new();
    };
    let mut tree = vec![root];
    let mut i = 0;
    while i < tree.len() {
        let parent = tree[i];
        tree.extend(
            table
                .iter()
                .filter(|p| p.ppid == parent && !tree.contains(&p.pid))
                .map(|p| p.pid)
                .collect::<Vec<_>>(),
        );
        i += 1;
    }
    let session_known = !matches!(me.sess.as_str(), "" | "0");
    let mut groups: Vec<u32> = table
        .iter()
        .filter(|p| tree.contains(&p.pid) || (session_known && p.sess == me.sess))
        .map(|p| p.pgid)
        .filter(|&g| g > 1 && g != me.pgid)
        .collect();
    groups.sort_unstable();
    groups.dedup();
    groups
}

fn same_moment(a: u64, b: u64) -> bool {
    a.abs_diff(b) <= START_TOLERANCE
}

/// What a record says.
#[derive(Debug, PartialEq, Eq)]
struct Record {
    pgid: u32,
    /// When the worker started, when the helper wrote it down.
    worker_start: Option<u64>,
    /// The helper's own process and its start time, when the helper wrote them down.
    helper: Option<(u32, u64)>,
}

fn parse(text: &str) -> Option<Record> {
    let nums: Vec<u64> = text
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    match nums[..] {
        [pgid] => Some(Record {
            pgid: u32::try_from(pgid).ok()?,
            worker_start: None,
            helper: None,
        }),
        [pgid, worker_start, helper, helper_start] => Some(Record {
            pgid: u32::try_from(pgid).ok()?,
            worker_start: Some(worker_start),
            helper: Some((u32::try_from(helper).ok()?, helper_start)),
        }),
        _ => None,
    }
}

/// Replaces the record in `run_dir` with the full one, for the worker `pid` that this process
/// started. Where a start time cannot be read the worker's own one-number record stays.
pub fn write_full(run_dir: &Path, pid: u32) -> io::Result<()> {
    let (Some(worker), Some(helper)) = (
        process_start_epoch(pid),
        process_start_epoch(std::process::id()),
    ) else {
        return Ok(());
    };
    let tmp = run_dir.join(format!("{RECORD}.tmp"));
    let _ = fs::remove_file(&tmp);
    let line = format!("{pid} {worker} {} {helper}\n", std::process::id());
    fsx::create_excl(&tmp, line.as_bytes(), 0o600, true)
        .map_err(|e| io::Error::other(e.py_str()))?;
    fs::rename(&tmp, run_dir.join(RECORD))
}

fn modified_epoch(path: &Path) -> Option<u64> {
    let m = fs::metadata(path).ok()?.modified().ok()?;
    m.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// Ends the worker groups whose helper is gone, and removes the run files they leave behind.
/// Returns how many groups it ended.
///
/// A record counts as stale when its helper is no longer running: no process has the recorded
/// number, or the process that has it started at another time. A group is signaled only when the
/// process leading it still started at the recorded time (when the record has none, no later than
/// the record's own modification time): a number the system gave to another process in between is
/// left alone. A group whose leader is gone is not signaled either: with no start time to check,
/// its number cannot be told from a new process's. The record, `settings.json` and `mcp.json` of
/// a stale run are removed in every case.
///
/// The caller (Task 20's job runner) calls this once when a helper starts, with the same `Env` it
/// uses for the run folders. Runs ended in an orderly way leave no record.
pub fn sweep_stale(env: &Env) -> usize {
    sweep_runs(&config::helper_dir(env).join("runs"), BARE_GRACE)
}

/// `sweep_stale` over the run folders in `runs`, leaving a one-number record alone for `grace`.
fn sweep_runs(runs: &Path, grace: Duration) -> usize {
    let Ok(entries) = fs::read_dir(runs) else {
        return 0;
    };
    let mut ended = 0;
    for entry in entries.flatten() {
        let dir = entry.path();
        let record = dir.join(RECORD);
        let Ok(text) = fs::read_to_string(&record) else {
            continue;
        };
        let Some(rec) = parse(&text) else {
            continue;
        };
        let stamp = modified_epoch(&record);
        let helper_live = match rec.helper {
            Some((pid, start)) => process_start_epoch(pid).is_some_and(|s| same_moment(s, start)),
            // The helper has not replaced the worker's own line yet: give it a moment.
            None => stamp.is_none_or(|t| now_epoch().saturating_sub(t) < grace.as_secs()),
        };
        if helper_live {
            continue;
        }
        let ours = match (process_start_epoch(rec.pgid), rec.worker_start, stamp) {
            (Some(s), Some(r), _) => same_moment(s, r),
            (Some(s), None, Some(t)) => s <= t + START_TOLERANCE,
            _ => false,
        };
        if ours {
            let below = groups_below(rec.pgid);
            sys::kill_group(rec.pgid);
            for group in below {
                sys::kill_group(group);
            }
            ended += 1;
        }
        remove_run_files(&dir);
    }
    ended
}

fn remove_run_files(dir: &Path) {
    for name in [RECORD, "settings.json", "mcp.json"] {
        let _ = fs::remove_file(dir.join(name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn etime_forms() {
        assert_eq!(parse_etime("   05"), Some(5));
        assert_eq!(parse_etime("01:05"), Some(65));
        assert_eq!(parse_etime("02:01:05"), Some(7265));
        assert_eq!(parse_etime("3-02:01:05"), Some(3 * 86_400 + 7265));
        assert_eq!(parse_etime(""), None);
    }

    #[test]
    fn records_parse() {
        assert_eq!(
            parse("42\n"),
            Some(Record {
                pgid: 42,
                worker_start: None,
                helper: None
            })
        );
        assert_eq!(
            parse("42 100 7 90\n"),
            Some(Record {
                pgid: 42,
                worker_start: Some(100),
                helper: Some((7, 90))
            })
        );
        assert_eq!(parse("42 100"), None);
        assert_eq!(parse("x"), None);
        assert_eq!(parse(""), None);
    }

    /// A `sleep` that leads a session of its own, as a worker does.
    fn leader() -> std::process::Child {
        let mut cmd = Command::new("sleep");
        cmd.arg("300");
        sys::new_session(&mut cmd);
        cmd.spawn().unwrap()
    }

    fn run_with_record(runs: &Path, name: &str, text: &str) -> PathBuf {
        let dir = runs.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(RECORD), text).unwrap();
        fs::write(dir.join("settings.json"), "{}").unwrap();
        dir
    }

    fn gone(mut child: std::process::Child) -> bool {
        for _ in 0..200 {
            if child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }

    #[test]
    fn a_one_number_record_waits_for_the_grace_then_ends_the_group() {
        let t = tempfile::tempdir().unwrap();
        let child = leader();
        let dir = run_with_record(t.path(), "r1", &format!("{}\n", child.id()));

        // Fresh: the helper may still be writing it.
        assert_eq!(sweep_runs(t.path(), Duration::from_secs(60)), 0);
        assert!(dir.join(RECORD).exists());

        // Old enough: the leader started no later than the record was written.
        assert_eq!(sweep_runs(t.path(), Duration::ZERO), 1);
        assert!(!dir.join(RECORD).exists());
        assert!(!dir.join("settings.json").exists());
        assert!(gone(child));
    }

    #[test]
    fn a_one_number_record_of_a_process_that_started_later_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let child = leader();
        let dir = run_with_record(t.path(), "r1", &format!("{}\n", child.id()));
        // The record is older than the process: the number was reused since.
        let old = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options()
            .write(true)
            .open(dir.join(RECORD))
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(sweep_runs(t.path(), Duration::ZERO), 0);
        let mut child = child;
        assert!(
            child.try_wait().unwrap().is_none(),
            "an unrelated process was killed"
        );
        assert!(!dir.join(RECORD).exists());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_record_that_does_not_parse_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let dir = run_with_record(t.path(), "r1", "garbage\n");
        assert_eq!(sweep_runs(t.path(), Duration::ZERO), 0);
        assert!(dir.join(RECORD).exists());
        // And a missing runs folder is no error.
        assert_eq!(sweep_runs(&t.path().join("none"), Duration::ZERO), 0);
    }

    #[test]
    fn our_own_start_time_is_close_to_now() {
        let s = process_start_epoch(std::process::id()).unwrap();
        assert!(s <= now_epoch() + 1);
        assert!(now_epoch() - s < 24 * 3600);
    }
}
