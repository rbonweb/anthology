//! The wall-clock cap on a test run (lead ruling, Task 20): a safety stop for a test that loops
//! while it still prints. It is its own test binary, so that writing the fake `docker` script
//! never races a program another test starts.

use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::container::{DockerTests, TestRunner, TestSpec};

/// A `docker` that answers `rm`, and otherwise prints a line every 50 ms for 5 seconds (a loop
/// that is long next to the wall in the test, and ends by itself if the wall does not stop it).
fn fake_docker(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("docker");
    let script = "#!/bin/sh\n[ \"$1\" = rm ] && exit 0\ni=0\nwhile [ $i -lt 100 ]; do echo tick; sleep 0.05; i=$((i+1)); done\n";
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_test_that_loops_while_printing_is_stopped_at_the_wall() {
    let work = tempfile::tempdir().unwrap();
    let job = tempfile::tempdir().unwrap();
    let tests = DockerTests {
        docker: fake_docker(work.path()),
        env: Env::default().with_os("PATH", std::env::var_os("PATH").expect("PATH is set")),
    };
    let spec = TestSpec {
        command: "loop".to_string(),
        image: "rust:1".to_string(),
    };
    let started = Instant::now();
    let out = tests.run_capped(
        job.path(),
        &spec,
        Duration::from_secs(60),
        Duration::from_millis(600),
    );
    let took = started.elapsed();
    assert!(out.stalled, "{out:?}");
    assert!(!out.passed);
    assert!(out.tail.contains("tick"), "{out:?}");
    assert!(took >= Duration::from_millis(500), "{took:?}");
    assert!(took < Duration::from_secs(20), "{took:?}");
}
