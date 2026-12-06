//! The test container: the options it runs with, and what a pass, a fail and a silent hang look
//! like. A fake `docker` script stands in for the real one.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::container::{
    DockerTests, TestRunner, TestSpec, check_inputs, container_gid, test_args,
};

/// One fake `docker` for every test, written once before any test starts a program: a script that
/// is still open for writing while another thread forks fails to start (ETXTBSY).
///
/// It logs its arguments to `$FAKE_LOG`, answers `rm` and otherwise acts as `$FAKE_MODE` says.
fn fake_docker() -> &'static Path {
    static DOCKER: OnceLock<PathBuf> = OnceLock::new();
    DOCKER.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap().keep();
        let path = dir.join("docker");
        let script = r#"#!/bin/sh
echo "$@" >> "$FAKE_LOG"
[ "$1" = rm ] && exit 0
case "$FAKE_MODE" in
  pass) echo "all tests ran"; exit 0 ;;
  fail) echo "1 failed: test_x"; exit 1 ;;
  noisy)
    i=0
    while [ $i -lt 400 ]; do echo "line $i ............................................."; i=$((i+1)); done
    echo "END-MARK"
    exit 1 ;;
  silent) sleep 30 ;;
esac
"#;
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    })
}

fn spec() -> TestSpec {
    TestSpec {
        command: "cargo test -q".to_string(),
        image: "rust:1".to_string(),
    }
}

/// A runner over the fake, in `mode`, and the file the fake logs to.
fn runner(mode: &str) -> (DockerTests, tempfile::TempDir) {
    let work = tempfile::tempdir().unwrap();
    let env = Env::default()
        .with_os("PATH", std::env::var_os("PATH").expect("PATH is set"))
        .with("FAKE_MODE", mode)
        .with_os("FAKE_LOG", work.path().join("log"));
    let tests = DockerTests {
        docker: fake_docker().to_path_buf(),
        env,
    };
    (tests, work)
}

fn has_pair(args: &[String], key: &str, value: &str) -> bool {
    args.windows(2).any(|w| w[0] == key && w[1] == value)
}

#[test]
fn test_args_hold_no_socket_no_env_and_no_network() {
    let args = test_args(Path::new("/work/job"), &spec(), 1000, 1001, "ctr-1", None);
    assert_eq!(args[0], "run");
    assert!(args.contains(&"--rm".to_string()));
    assert!(has_pair(&args, "--name", "ctr-1"));
    assert!(has_pair(&args, "--network", "none"));
    assert!(has_pair(&args, "--user", "1000:1001"));
    assert!(has_pair(&args, "--cap-drop", "ALL"));
    assert!(has_pair(&args, "--security-opt", "no-new-privileges"));
    assert!(has_pair(&args, "--pids-limit", "512"));
    assert!(has_pair(&args, "--memory", "2g"));
    assert!(has_pair(&args, "-v", "/work/job:/w"));
    assert!(has_pair(&args, "-w", "/w"));
    // The image, then the command through `sh -c`, last.
    assert_eq!(
        args[args.len() - 4..],
        ["rust:1", "sh", "-c", "cargo test -q"]
    );

    let mounts = args.iter().filter(|a| *a == "-v").count();
    assert_eq!(mounts, 1, "only the job folder is mounted");
    for a in &args {
        assert!(!a.contains("docker.sock"), "{a}");
    }
    for flag in [
        "-e",
        "--env",
        "--env-file",
        "--privileged",
        "--volumes-from",
    ] {
        assert!(!args.iter().any(|a| a == flag), "{flag}");
    }
    assert!(!has_pair(&args, "--network", "host"));
}

#[test]
fn inputs_that_would_change_the_docker_line_are_refused() {
    let ok = spec();
    assert!(check_inputs(Path::new("/work/job"), &ok, 1000).is_ok());
    let dash = TestSpec {
        image: "-v=/:/host".to_string(),
        ..spec()
    };
    assert!(check_inputs(Path::new("/work/job"), &dash, 1000).is_err());
    let none = TestSpec {
        image: String::new(),
        ..spec()
    };
    assert!(check_inputs(Path::new("/work/job"), &none, 1000).is_err());
    assert!(check_inputs(Path::new("/work/a:b"), &ok, 1000).is_err());
    assert!(check_inputs(Path::new("/work/a,b"), &ok, 1000).is_err());
    assert!(check_inputs(Path::new("/work/job"), &ok, 0).is_err());
}

#[test]
fn a_folder_in_the_root_group_runs_with_the_users_own_group() {
    // A normal group is used as it is, whatever the user's own is.
    assert_eq!(container_gid(1001, 20), Ok(1001));
    assert_eq!(container_gid(1001, 0), Ok(1001));
    // macOS gives a folder under /tmp the group wheel (gid 0): the user's own group stands in.
    assert_eq!(container_gid(0, 20), Ok(20));
    // Both root: the container would run with group 0, which is refused.
    let refusal = container_gid(0, 0).unwrap_err();
    assert_eq!(refusal, "refused: the job folder belongs to the root group");
}

#[test]
fn a_refused_input_never_reaches_docker() {
    let parent = tempfile::tempdir().unwrap();
    let folder = parent.path().join("a:b");
    std::fs::create_dir(&folder).unwrap();
    let (tests, work) = runner("pass");
    let out = tests.run(&folder, &spec(), Duration::from_secs(20));
    assert!(!out.passed && !out.stalled, "{out:?}");
    assert!(out.refused, "a refusal is not a test failure: {out:?}");
    assert!(out.tail.contains("refused"), "{out:?}");
    assert!(!work.path().join("log").exists(), "docker was started");
}

#[test]
fn a_failing_suite_is_not_a_refusal() {
    let folder = tempfile::tempdir().unwrap();
    let (tests, _work) = runner("fail");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(!out.passed && !out.refused, "{out:?}");
}

#[test]
fn a_passing_and_a_failing_suite() {
    let folder = tempfile::tempdir().unwrap();

    let (tests, _work) = runner("pass");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(out.passed && !out.stalled, "{out:?}");
    assert!(out.tail.contains("all tests ran"));

    let (tests, _work) = runner("fail");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(!out.passed && !out.stalled, "{out:?}");
    assert!(out.tail.contains("1 failed: test_x"));
}

#[test]
fn a_run_that_did_not_pass_is_removed_by_name_and_one_that_passed_is_not() {
    let folder = tempfile::tempdir().unwrap();
    let (tests, work) = runner("fail");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(!out.passed && !out.stalled, "{out:?}");
    let log = std::fs::read_to_string(work.path().join("log")).unwrap();
    assert!(log.lines().any(|l| l.starts_with("rm -f ")), "{log}");

    let (tests, work) = runner("pass");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(out.passed, "{out:?}");
    let log = std::fs::read_to_string(work.path().join("log")).unwrap();
    assert!(!log.lines().any(|l| l.starts_with("rm ")), "{log}");
}

#[test]
fn a_job_run_carries_the_run_label() {
    let folder = tempfile::tempdir().unwrap();
    let (tests, work) = runner("pass");
    let out = tests.run_for_job(folder.path(), &spec(), Duration::from_secs(20), None, "r-7");
    assert!(out.passed, "{out:?}");
    let log = std::fs::read_to_string(work.path().join("log")).unwrap();
    assert!(log.contains("--label anthology-helper-run=r-7"), "{log}");

    // With a flag, the same label.
    let flag = std::sync::atomic::AtomicBool::new(false);
    let (tests, work) = runner("pass");
    let out = tests.run_for_job(
        folder.path(),
        &spec(),
        Duration::from_secs(20),
        Some(&flag),
        "r-8",
    );
    assert!(out.passed, "{out:?}");
    let log = std::fs::read_to_string(work.path().join("log")).unwrap();
    assert!(log.contains("--label anthology-helper-run=r-8"), "{log}");
}

#[test]
fn the_tail_keeps_the_last_8000_characters() {
    let folder = tempfile::tempdir().unwrap();
    let (tests, _work) = runner("noisy");
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(20));
    assert!(!out.passed);
    assert_eq!(out.tail.chars().count(), 8000);
    assert!(out.tail.trim_end().ends_with("END-MARK"));
    assert!(!out.tail.contains("line 0 "));
}

#[test]
fn a_silent_test_run_is_stopped_at_the_stall_time() {
    let folder = tempfile::tempdir().unwrap();
    let (tests, work) = runner("silent");
    let start = Instant::now();
    let out = tests.run(folder.path(), &spec(), Duration::from_secs(1));
    assert!(out.stalled && !out.passed, "{out:?}");
    assert!(
        start.elapsed() < Duration::from_secs(20),
        "the fake sleeps 30 s; the run must not wait for it"
    );

    // The container is removed by name afterwards: `docker rm -f <the --name it ran with>`.
    let log = std::fs::read_to_string(work.path().join("log")).unwrap();
    let run_line = log.lines().find(|l| l.starts_with("run ")).expect("a run");
    let name = run_line
        .split(' ')
        .skip_while(|a| *a != "--name")
        .nth(1)
        .expect("a --name");
    assert!(
        log.lines().any(|l| l == format!("rm -f {name}")),
        "no rm -f {name} in:\n{log}"
    );
}
