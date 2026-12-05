//! The dedicated CI runner (docs/ci-runners.md). One rule decides where a job runs
//! (`ci/jobs/route.sh`, the `route` job of ci.yml): only this repository's own code, a push or a
//! pull request from a branch of this repository, goes to the runner; a fork pull request, a manual
//! or scheduled run and every other event stay on GitHub-hosted runners. The tests hold ci.yml to
//! that rule (no job can name the runner label itself) and run the runner's scripts with stubs.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

use repo_tests::repo;
use repo_tests::yaml::{self, Yaml};

const ROUTE: &str = "ci/jobs/route.sh";
const RUNNER: &str = "ci/runner/runner.sh";
const ENTRYPOINT: &str = "ci/runner/entrypoint.sh";
const HOOK: &str = "ci/runner/job-started.sh";
const DOCKERFILE: &str = "ci/runner/Dockerfile";
const PAGE: &str = "docs/ci-runners.md";
const REPOSITORY: &str = "rbonweb/anthology";
const DEDICATED_JSON: &str = r#"["self-hosted","linux","x64","anthology"]"#;
const HOSTED_JSON: &str = r#""ubuntu-latest""#;
const ROUTED: &str = "${{ fromJSON(needs.route.outputs.runner) }}";

/// The Linux shards that run on the dedicated runner. The other four run on GitHub-hosted runners,
/// so no shard waits for a slot: four runners take four shards (and the other dedicated jobs), and
/// GitHub takes the rest in parallel. The four are the ones the measured run found lightest.
const DEDICATED_SHARDS: [&str; 4] = ["plain-rest-2", "all-rest-2", "plain-rest-3", "all-rest-3"];

/// The `runs-on` of `rust-test-linux-shard`: the route answer for a shard in `DEDICATED_SHARDS`,
/// a hosted label for every other shard (so a shard name nobody listed is hosted).
const SHARD_RUNS_ON: &str = "${{ contains(fromJSON('[\"plain-rest-2\",\"all-rest-2\",\"plain-rest-3\",\"all-rest-3\"]'), matrix.name) && fromJSON(needs.route.outputs.runner) || 'ubuntu-latest' }}";

/// The jobs of ci.yml that take the route job's answer. Only where the dedicated runner measured
/// at least as fast as GitHub (docs/ci-runners.md has the numbers):
/// - `ledger`, `startup-budget` and `shims-distros`;
/// - `atl-test`, since the machine sets `net.core.fb_tunnels_only_for_init_net=2`: without it a
///   container with no network holds tunnel devices besides `lo`, and `scripts/atl-net-test.sh`
///   fails;
/// - four of the eight Linux shards (`DEDICATED_SHARDS`).
///
/// The rest stay on a GitHub-hosted label on purpose: `rust-lint` (98 s against 81 s), the short
/// ones (`version-bump`, `memory-diff`, `vendor-check`, `lock-fresh`, `mods`, `deny`), the macOS
/// ones, and `cli-syntax` and `fuzz-build`, which run cargo, rustup and npm on the host, which the
/// runner image does not carry.
const DEDICATED: [&str; 5] = [
    "startup-budget",
    "atl-test",
    "rust-test-linux-shard",
    "shims-distros",
    "ledger",
];

fn text<'a>(y: &'a Yaml, key: &str) -> &'a str {
    y[key].as_str().unwrap_or("")
}

fn ci() -> Yaml {
    yaml::load_file(".github/workflows/ci.yml")
}

fn workflows() -> Vec<String> {
    repo::list_dir(".github/workflows")
        .into_iter()
        .filter(|n| is_workflow(n))
        .collect()
}

/// GitHub runs a file with either extension as a workflow.
fn is_workflow(name: &str) -> bool {
    name.ends_with(".yml") || name.ends_with(".yaml")
}

/// Every scalar anywhere under `y`, as text.
fn scalars(y: &Yaml, out: &mut Vec<String>) {
    match y {
        Yaml::Hash(h) => h.values().for_each(|v| scalars(v, out)),
        Yaml::Array(a) => a.iter().for_each(|v| scalars(v, out)),
        Yaml::String(s) => out.push(s.clone()),
        _ => {}
    }
}

/// The values a label in a matrix can take that would send a job to the runner: the label that
/// names it (a matrix value reaches `runs-on` through `${{ matrix.x }}`, where no other check
/// sees it) and the word that every self-hosted label list starts with.
fn names_the_runner(matrix: &Yaml) -> Option<String> {
    let mut values = Vec::new();
    scalars(matrix, &mut values);
    values
        .into_iter()
        .find(|v| ["anthology", "self-hosted"].contains(&v.trim().to_lowercase().as_str()))
}

// ---- the rule: ci/jobs/route.sh ------------------------------------------------------------

/// The `runner=` line `route.sh` writes for these inputs.
fn route(event: &str, repository: &str, head: &str, switch: &str) -> String {
    route_by(event, repository, head, switch, "someone", "someone")
}

/// The same, for a run started by `actor` (github.actor) of a pull request written by `author`
/// (github.event.pull_request.user.login, empty for any other event).
fn route_by(
    event: &str,
    repository: &str,
    head: &str,
    switch: &str,
    actor: &str,
    author: &str,
) -> String {
    let out = Command::new("sh")
        .arg(repo::path(ROUTE))
        .env("EVENT_NAME", event)
        .env("REPOSITORY", repository)
        .env("HEAD_REPOSITORY", head)
        .env("SWITCH", switch)
        .env("ACTOR", actor)
        .env("PR_AUTHOR", author)
        .output()
        .expect("sh ran");
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 1, "{stdout}");
    lines[0]
        .strip_prefix("runner=")
        .unwrap_or_else(|| panic!("no runner= in {stdout}"))
        .to_string()
}

/// The value of the repository variable `ANTHOLOGY_CI_RUNNER` that turns the dedicated runner on.
/// The machine measured slower than GitHub for a full run, so the default is GitHub-hosted: it
/// stays registered, and unused until the variable says `dedicated`.
const ON: &str = "dedicated";

#[test]
fn a_push_to_this_repository_goes_to_the_dedicated_runner_when_it_is_switched_on() {
    assert_eq!(route("push", REPOSITORY, "", ON), DEDICATED_JSON);
}

#[test]
fn a_pull_request_from_a_branch_of_this_repository_goes_to_the_dedicated_runner_when_on() {
    assert_eq!(
        route("pull_request", REPOSITORY, REPOSITORY, ON),
        DEDICATED_JSON
    );
}

#[test]
fn a_fork_pull_request_stays_on_github() {
    assert_eq!(
        route("pull_request", REPOSITORY, "someone/anthology", ON),
        HOSTED_JSON
    );
    // The head repository is gone (a deleted fork): unknown is not trusted.
    assert_eq!(route("pull_request", REPOSITORY, "", ON), HOSTED_JSON);
    // A fork that looks like this repository only by a prefix or a suffix.
    for head in [
        "rbonweb/anthology-x",
        "xrbonweb/anthology",
        "rbonweb/Anthology",
    ] {
        assert_eq!(
            route("pull_request", REPOSITORY, head, ON),
            HOSTED_JSON,
            "{head}"
        );
    }
}

#[test]
fn every_other_event_stays_on_github() {
    for event in [
        "pull_request_target",
        "workflow_dispatch",
        "schedule",
        "issue_comment",
        "workflow_run",
        "release",
    ] {
        // Even with a head repository that matches: only push and pull_request are ours.
        assert_eq!(
            route(event, REPOSITORY, REPOSITORY, ON),
            HOSTED_JSON,
            "{event:?}"
        );
    }
}

#[test]
fn a_run_in_another_repository_stays_on_github() {
    // A fork of this repository has no dedicated runner: its jobs would wait for one forever.
    assert_eq!(route("push", "someone/anthology", "", ON), HOSTED_JSON);
    assert_eq!(
        route("pull_request", "someone/anthology", "someone/anthology", ON),
        HOSTED_JSON
    );
}

#[test]
fn the_default_is_github_and_only_the_word_dedicated_turns_the_runner_on() {
    // The variable is unset (empty in the workflow): everything stays on GitHub, for our own code
    // too. The runner is registered and unused.
    for (event, head) in [("push", ""), ("pull_request", REPOSITORY)] {
        assert_eq!(route(event, REPOSITORY, head, ""), HOSTED_JSON, "{event}");
        // Any other value is not the switch: `github` is the old off value and stays off.
        for switch in ["github", "GitHub", "Dedicated", "true", "1", " dedicated"] {
            assert_eq!(
                route(event, REPOSITORY, head, switch),
                HOSTED_JSON,
                "{event} {switch:?}"
            );
        }
        assert_eq!(
            route(event, REPOSITORY, head, ON),
            DEDICATED_JSON,
            "{event}"
        );
    }
}

#[test]
fn a_dependabot_pull_request_stays_on_github() {
    // Dependabot opens its pull requests from a branch of this repository, but what they run is
    // a new version of a dependency that nobody here has read: build scripts and tests of other
    // people's code. They are hosted, whoever re-runs them.
    const BOT: &str = "dependabot[bot]";
    for (actor, author) in [
        (BOT, BOT),
        // A maintainer re-runs the checks: the author is still the bot.
        ("someone", BOT),
        // The bot starts a run on a pull request that is not its own.
        (BOT, "someone"),
        (BOT, ""),
    ] {
        assert_eq!(
            route_by("pull_request", REPOSITORY, REPOSITORY, ON, actor, author),
            HOSTED_JSON,
            "{actor} {author}"
        );
    }
    // The bot's push (it makes none today) is hosted too.
    assert_eq!(route_by("push", REPOSITORY, "", ON, BOT, ""), HOSTED_JSON);
    // A person's pull request and push still go to the runner.
    assert_eq!(
        route_by("pull_request", REPOSITORY, REPOSITORY, ON, "me", "me"),
        DEDICATED_JSON
    );
    assert_eq!(
        route_by("push", REPOSITORY, "", ON, "me", ""),
        DEDICATED_JSON
    );
}

#[test]
fn route_needs_its_inputs() {
    let out = Command::new("sh")
        .arg(repo::path(ROUTE))
        .env_remove("EVENT_NAME")
        .env("REPOSITORY", REPOSITORY)
        .output()
        .unwrap();
    assert!(!out.status.success());
}

// ---- ci.yml: nothing can name the runner label itself --------------------------------------

#[test]
fn the_route_job_is_a_hosted_job_that_reads_the_event_by_env() {
    let ci = ci();
    let job = &ci["jobs"]["route"];
    assert!(!job.is_badvalue(), "ci.yml has no job route");
    assert_eq!(text(job, "runs-on"), "ubuntu-latest");
    assert!(job["needs"].is_badvalue(), "route waits for nothing");
    assert!(job["if"].is_badvalue(), "route always runs");
    assert_eq!(
        text(&job["outputs"], "runner"),
        "${{ steps.pick.outputs.runner }}"
    );
    let step = yaml::items(&job["steps"])
        .iter()
        .find(|s| text(s, "id") == "pick")
        .expect("a step with id pick");
    assert_eq!(
        text(step, "run").trim_end(),
        r#"ci/jobs/route.sh >>"$GITHUB_OUTPUT""#
    );
    for (key, value) in [
        ("EVENT_NAME", "${{ github.event_name }}"),
        ("REPOSITORY", "${{ github.repository }}"),
        (
            "HEAD_REPOSITORY",
            "${{ github.event.pull_request.head.repo.full_name }}",
        ),
        ("SWITCH", "${{ vars.ANTHOLOGY_CI_RUNNER }}"),
        ("ACTOR", "${{ github.actor }}"),
        ("PR_AUTHOR", "${{ github.event.pull_request.user.login }}"),
    ] {
        assert_eq!(text(&step["env"], key), value, "{key}");
    }
}

#[test]
fn a_job_runs_on_a_hosted_label_or_on_the_route_answer_and_nothing_else() {
    let ci = ci();
    let jobs = ci["jobs"].as_hash().expect("jobs");
    let mut routed = BTreeSet::new();
    for (name, job) in jobs {
        let name = name.as_str().unwrap();
        let runs_on = text(job, "runs-on");
        if runs_on == ROUTED || runs_on == SHARD_RUNS_ON {
            routed.insert(name.to_string());
            let needs = yaml::strings(&job["needs"]);
            let direct = job["needs"].as_str() == Some("route");
            assert!(
                direct || needs.iter().any(|n| n == "route"),
                "{name} reads route without needing it"
            );
        } else {
            assert!(
                ["ubuntu-latest", "macos-15"].contains(&runs_on),
                "{name} runs on {runs_on:?}: a job takes a hosted label or the route answer"
            );
        }
    }
    let want: BTreeSet<String> = DEDICATED.iter().map(|s| s.to_string()).collect();
    assert_eq!(routed, want);
}

#[test]
fn exactly_four_of_the_eight_shards_run_on_the_dedicated_runner_and_the_rest_on_github() {
    let job = &ci()["jobs"]["rust-test-linux-shard"];
    assert_eq!(text(job, "runs-on"), SHARD_RUNS_ON);
    // The names are the ones rust-scope.sh gives a full run: `<features>-rest-<n>` and
    // `<features>-replay`, for plain and all.
    let all: BTreeSet<String> = ["plain", "all"]
        .iter()
        .flat_map(|f| {
            ["rest-1", "rest-2", "rest-3", "replay"]
                .iter()
                .map(move |p| format!("{f}-{p}"))
        })
        .collect();
    assert_eq!(all.len(), 8);
    let dedicated: BTreeSet<String> = DEDICATED_SHARDS.iter().map(|s| s.to_string()).collect();
    assert_eq!(dedicated.len(), 4, "four distinct shards");
    assert!(dedicated.is_subset(&all), "{dedicated:?}");
    // The list in the expression is the list the test names, in the same order.
    let list = format!(
        "[{}]",
        DEDICATED_SHARDS
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(",")
    );
    assert!(SHARD_RUNS_ON.contains(&format!("fromJSON('{list}')")));
    // The shard job needs `route` like every routed job, and a shard that is not listed (or a
    // route answer that says hosted) lands on a hosted label, never on the dedicated one.
    assert!(
        yaml::strings(&job["needs"]).contains(&"route".to_string()),
        "{job:?}"
    );
    assert!(SHARD_RUNS_ON.ends_with("|| 'ubuntu-latest' }}"));
}

#[test]
fn the_runner_label_is_named_in_one_place_only() {
    // route.sh holds the label list; no workflow, and no other script, spells it.
    let route = repo::read(ROUTE);
    assert!(route.contains("self-hosted"), "{ROUTE} names the label");
    for name in workflows() {
        let text = repo::read(&format!(".github/workflows/{name}"));
        assert!(!text.contains("self-hosted"), "{name} names self-hosted");
        // The trigger, not a comment that explains why a workflow has none.
        let triggers = &yaml::load_file(&format!(".github/workflows/{name}"))["on"];
        assert!(
            !yaml::has(triggers, "pull_request_target"),
            "{name} uses pull_request_target"
        );
    }
}

#[test]
fn no_matrix_value_in_any_workflow_names_the_runner() {
    for name in workflows() {
        let wf = yaml::load_file(&format!(".github/workflows/{name}"));
        for (job, body) in wf["jobs"].as_hash().expect("jobs") {
            if let Some(v) = names_the_runner(&body["strategy"]["matrix"]) {
                panic!(
                    "{name}:{}: a matrix value names the runner: {v:?}",
                    job.as_str().unwrap_or("?")
                );
            }
        }
    }
}

#[test]
fn the_matrix_check_sees_a_bare_label_in_a_list_a_map_and_an_include() {
    for matrix in [
        "os: [ubuntu-latest, anthology]",
        "os:\n  - Anthology",
        "include:\n  - runner: self-hosted\n    name: x",
        "os:\n  group:\n    - [linux, anthology]",
    ] {
        assert!(names_the_runner(&yaml::load(matrix)).is_some(), "{matrix}");
    }
    for matrix in [
        "os: [ubuntu-latest, macos-15]",
        "name: [anthology-x]",
        "n: [1, 2]",
    ] {
        assert!(names_the_runner(&yaml::load(matrix)).is_none(), "{matrix}");
    }
}

#[test]
fn workflows_are_found_by_both_yaml_extensions() {
    // A `.yaml` workflow is a workflow to GitHub: it must not escape the checks above.
    assert!(is_workflow("ci.yml") && is_workflow("extra.yaml"));
    assert!(!is_workflow("README.md") && !is_workflow("notes.yml.txt"));
    assert!(workflows().contains(&"ci.yml".to_string()));
}

#[test]
fn no_other_workflow_can_reach_the_runner() {
    // The release, scheduled and manual workflows hold secrets or write access: all hosted.
    for name in workflows().into_iter().filter(|n| n != "ci.yml") {
        let wf = yaml::load_file(&format!(".github/workflows/{name}"));
        for (job, body) in wf["jobs"].as_hash().expect("jobs") {
            let runs_on = text(body, "runs-on");
            assert!(
                runs_on.starts_with("ubuntu-")
                    || runs_on.starts_with("macos-")
                    || runs_on.starts_with("${{ matrix."),
                "{name}:{}: {runs_on:?}",
                job.as_str().unwrap_or("?")
            );
        }
    }
}

#[test]
fn a_dedicated_shard_keeps_its_cache_in_docker_volumes_and_leaves_actions_cache_to_github() {
    let ci = ci();
    let job = &ci["jobs"]["rust-test-linux-shard"];
    let hosted = "runner.environment == 'github-hosted'";
    for step in yaml::items(&job["steps"]) {
        let run = text(step, "run");
        let uses = text(step, "uses");
        if run.contains("rust-cache.sh") || uses.starts_with("actions/cache/") {
            assert!(
                text(step, "if").contains(hosted),
                "{run}{uses}: {}",
                text(step, "if")
            );
        }
    }
}

#[test]
fn every_linux_step_that_runs_the_rust_tests_builds_at_opt_level_1() {
    // Unoptimized test code runs about four times slower per thread on the dedicated machine
    // (indirect calls and returns are 4 to 7 times slower on its vCPUs): at opt-level 1 the
    // slowest shard went from 619 s to 134 s. The same setting runs on GitHub-hosted runners, so
    // both measure the same build. The dev profile keeps debug assertions and overflow checks.
    let ci = ci();
    let mut seen = Vec::new();
    for (name, job) in ci["jobs"].as_hash().expect("jobs") {
        if text(job, "runs-on").starts_with("macos-") {
            continue;
        }
        for step in yaml::items(&job["steps"]) {
            let run = text(step, "run");
            if ![
                "scripts/rust-test.sh",
                "ci/jobs/rust-test-linux.sh",
                "scripts/atl-test.sh",
            ]
            .iter()
            .any(|s| run.contains(s))
            {
                continue;
            }
            let name = name.as_str().unwrap();
            assert_eq!(
                text(&step["env"], "CARGO_PROFILE_DEV_OPT_LEVEL"),
                "1",
                "{name}: a step that runs scripts/rust-test.sh sets CARGO_PROFILE_DEV_OPT_LEVEL"
            );
            seen.push(name.to_string());
        }
    }
    assert!(
        seen.contains(&"rust-test-linux-shard".to_string()),
        "{seen:?}"
    );
    assert!(seen.contains(&"startup-budget".to_string()), "{seen:?}");
    // atl's own suite has a timing test (a 60 s bound) that unoptimized code on the dedicated
    // machine missed: its script passes the setting through `env -i` as well.
    assert!(seen.contains(&"atl-test".to_string()), "{seen:?}");
    let atl = repo::read("scripts/atl-test.sh");
    assert!(
        atl.contains(r#"CARGO_PROFILE_DEV_OPT_LEVEL="$CARGO_PROFILE_DEV_OPT_LEVEL""#)
            && atl.contains(r#"-e CARGO_PROFILE_DEV_OPT_LEVEL="${CARGO_PROFILE_DEV_OPT_LEVEL:-}""#),
        "scripts/atl-test.sh does not pass CARGO_PROFILE_DEV_OPT_LEVEL on"
    );
    let text = repo::read(".github/workflows/ci.yml");
    for off in ["DEBUG_ASSERTIONS", "OVERFLOW_CHECKS"] {
        assert!(!text.contains(off), "ci.yml turns {off} off");
    }
}

#[test]
fn the_dedicated_runner_is_told_how_much_of_the_machine_it_gets() {
    // The shards read these from the runner container's environment.
    let script = repo::read(RUNNER);
    for key in [
        "CARGO_BUILD_JOBS",
        "ANTHOLOGY_DOCKER_CPUS",
        "ANTHOLOGY_DOCKER_MEMORY",
    ] {
        assert!(script.contains(key), "{key}");
    }
}

// ---- ci/runner/runner.sh -------------------------------------------------------------------

/// A `docker` that records every call, one per line, and answers `stat`-free: the script reads
/// the socket group from `stat`, which the test replaces too.
fn stub(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn with_stubs(dir: &Path) -> std::ffi::OsString {
    stub(dir, "docker", r#"printf '%s\n' "$*" >>"$CALLS""#);
    stub(dir, "stat", "echo 989");
    let mut path = vec![dir.to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    std::env::join_paths(path).unwrap()
}

fn runner(args: &[&str], envs: &[(&str, &str)]) -> (Output, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let calls = dir.path().join("calls");
    let mut cmd = Command::new("sh");
    cmd.arg(repo::path(RUNNER))
        .args(args)
        .env("PATH", with_stubs(dir.path()))
        .env("CALLS", &calls);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    let recorded = fs::read_to_string(&calls).unwrap_or_default();
    (out, recorded.lines().map(str::to_string).collect())
}

#[test]
fn start_runs_the_runner_in_a_container_that_restarts_and_holds_no_token() {
    let (out, calls) = runner(&["start", "2"], &[]);
    assert!(out.status.success(), "{out:?}");
    let run = calls
        .iter()
        .find(|c| c.starts_with("run -d"))
        .unwrap_or_else(|| panic!("no docker run -d in {calls:?}"));
    for part in [
        "--name anthology-runner-2",
        "--restart unless-stopped",
        "--group-add 989",
        "-v /var/run/docker.sock:/var/run/docker.sock",
        "-v anthology-runner-2-state:/state",
        "-v /srv/anthology-runner-2/work:/srv/anthology-runner-2/work",
        "-e ANTHOLOGY_RUNNER_WORK=/srv/anthology-runner-2/work",
        "--security-opt no-new-privileges",
        // Eight runners share the machine: 4 CPUs (never fewer: a 2 CPU cap made the process-spawn
        // bound repo-tests shard three times slower) and 3500 MB each by default.
        "--cpus 4",
        "--memory 3500m",
        "-e CARGO_BUILD_JOBS=4",
        "-e ANTHOLOGY_DOCKER_CPUS=4",
        "-e ANTHOLOGY_DOCKER_MEMORY=3500m",
        // The machine's CPUs are slower than GitHub's: the timing tests stretch their bounds.
        "-e ANTHOLOGY_PERF_FACTOR=2",
        // Eight target folders share one disk: no debug info keeps each small.
        "-e CARGO_PROFILE_DEV_DEBUG=0",
    ] {
        assert!(run.contains(part), "{part}: {run}");
    }
    assert!(run.ends_with(" run"), "{run}");
    // Never root, never privileged, no host network, no token.
    for bad in ["--privileged", "--user", "--network host", "TOKEN", "token"] {
        assert!(!run.contains(bad), "{bad}: {run}");
    }
    // The work folder is made once, owned by the runner user, by a throwaway container.
    assert!(
        calls
            .iter()
            .any(|c| c.starts_with("run --rm")
                && c.contains("mkdir -p /srv/anthology-runner-2/work")),
        "{calls:?}"
    );
}

#[test]
fn the_share_of_the_machine_follows_the_environment() {
    let (out, calls) = runner(
        &["start", "1"],
        &[
            ("ANTHOLOGY_RUNNER_CPUS", "8"),
            ("ANTHOLOGY_RUNNER_MEMORY", "14g"),
            ("ANTHOLOGY_PERF_FACTOR", "3"),
        ],
    );
    assert!(out.status.success(), "{out:?}");
    let run = calls.iter().find(|c| c.starts_with("run -d")).unwrap();
    for part in [
        "--cpus 8",
        "--memory 14g",
        "-e CARGO_BUILD_JOBS=8",
        "-e ANTHOLOGY_DOCKER_CPUS=8",
        "-e ANTHOLOGY_DOCKER_MEMORY=14g",
        "-e ANTHOLOGY_PERF_FACTOR=3",
    ] {
        assert!(run.contains(part), "{part}: {run}");
    }
}

#[test]
fn a_runner_number_is_a_small_whole_number() {
    for bad in ["", "0", "x", "1;rm", "../1", "10"] {
        let (out, calls) = runner(&["start", bad], &[]);
        assert!(!out.status.success(), "{bad:?}");
        assert!(calls.is_empty(), "{bad:?}: {calls:?}");
    }
    let (out, _) = runner(&["frobnicate", "1"], &[]);
    assert!(!out.status.success());
}

#[test]
fn stop_removes_only_the_named_runner_container() {
    let (out, calls) = runner(&["stop", "2"], &[]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(calls, ["rm -f anthology-runner-2"]);
}

#[test]
fn the_runner_script_writes_no_file_and_names_no_host() {
    let script = repo::read(RUNNER);
    assert!(
        !script.contains(">>") && !script.contains("tee "),
        "no file writes on the host"
    );
    assert!(!script.contains("ssh "), "the script runs where Docker is");
}

// ---- ci/runner/entrypoint.sh ----------------------------------------------------------------

struct Entry {
    home: tempfile::TempDir,
    state: tempfile::TempDir,
}

impl Entry {
    fn new() -> Entry {
        let e = Entry {
            home: tempfile::tempdir().unwrap(),
            state: tempfile::tempdir().unwrap(),
        };
        // Stand-ins for the runner's own scripts: config.sh makes the three files it makes, after
        // recording what it was given; run.sh records its environment.
        stub(
            e.home.path(),
            "config.sh",
            r#"{ echo "args: $*"; echo "token-env: ${ACTIONS_RUNNER_INPUT_TOKEN:-}"; } >"$RUNNER_HOME/config.log"
echo runner >"$RUNNER_HOME/.runner"
echo creds >"$RUNNER_HOME/.credentials"
echo rsa >"$RUNNER_HOME/.credentials_rsaparams""#,
        );
        stub(
            e.home.path(),
            "run.sh",
            r#"echo "hook: $ACTIONS_RUNNER_HOOK_JOB_STARTED" >"$RUNNER_HOME/run.log"
cat "$RUNNER_HOME/.runner" >>"$RUNNER_HOME/run.log""#,
        );
        e
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        use std::io::Write;
        use std::process::Stdio;
        let mut child = Command::new("sh")
            .arg(repo::path(ENTRYPOINT))
            .args(args)
            .env("RUNNER_HOME", self.home.path())
            .env("RUNNER_STATE", self.state.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // The script may refuse a bad name and exit before it reads stdin: a broken pipe is fine.
        let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
        child.wait_with_output().unwrap()
    }
}

#[test]
fn register_takes_the_token_from_stdin_and_keeps_only_the_runner_files() {
    let e = Entry::new();
    let out = e.run(&["register", "anthology-runner-1"], "TOKEN-VALUE-123\n");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = fs::read_to_string(e.home.path().join("config.log")).unwrap();
    // The token reaches config.sh by its environment, never by an argument.
    assert!(log.contains("token-env: TOKEN-VALUE-123"), "{log}");
    let args = log.lines().next().unwrap();
    assert!(!args.contains("TOKEN-VALUE-123"), "{args}");
    for want in [
        "--unattended",
        "--url https://github.com/rbonweb/anthology",
        "--name anthology-runner-1",
        "--labels anthology",
        "--work /srv/anthology-runner-1/work",
    ] {
        assert!(args.contains(want), "{want}: {args}");
    }
    // What the runner needs to come back is in the state folder; the token is nowhere on disk.
    for file in [".runner", ".credentials", ".credentials_rsaparams"] {
        assert!(e.state.path().join(file).is_file(), "{file}");
    }
    for dir in [e.home.path(), e.state.path()] {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            // config.log is the stub's own record of what it was given, not the entrypoint's.
            if path.is_file() && path.file_name().unwrap() != "config.log" {
                assert!(
                    !fs::read_to_string(&path)
                        .unwrap_or_default()
                        .contains("TOKEN-VALUE-123"),
                    "{path:?}"
                );
            }
        }
    }
}

#[test]
fn register_refuses_an_empty_token_and_a_bad_name() {
    let e = Entry::new();
    assert!(
        !e.run(&["register", "anthology-runner-1"], "")
            .status
            .success()
    );
    assert!(!e.run(&["register", "not-ours"], "T\n").status.success());
    assert!(!e.run(&["register"], "T\n").status.success());
    assert!(!e.home.path().join("config.log").exists());
}

#[test]
fn run_restores_the_registration_sets_the_job_hook_and_starts_the_runner() {
    let e = Entry::new();
    assert!(
        e.run(&["register", "anthology-runner-1"], "T\n")
            .status
            .success()
    );
    fs::remove_file(e.home.path().join(".runner")).unwrap();
    let out = e.run(&["run"], "");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let log = fs::read_to_string(e.home.path().join("run.log")).unwrap();
    // The runner refuses a hook that does not end in .sh, .ps1 or .js.
    assert!(
        log.contains("hook: /usr/local/bin/anthology-job-started.sh\n"),
        "{log}"
    );
    assert!(log.contains("runner"), "the registration came back: {log}");
}

#[test]
fn run_without_a_registration_says_so() {
    let e = Entry::new();
    let out = e.run(&["run"], "");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("register"));
    assert!(!e.home.path().join("run.log").exists());
}

// ---- ci/runner/job-started.sh ---------------------------------------------------------------

/// A `docker` for the hook: `ps` lists three containers (the runner itself, a job's container
/// that mounts the work folder, and one that has nothing to do with it), `inspect` describes
/// them, and every other call is recorded. `PS_IDS` overrides the list.
fn hook_docker(dir: &Path) -> std::ffi::OsString {
    stub(
        dir,
        "docker",
        r#"case "$1" in
    ps) for id in ${PS_IDS-aaa bbb ccc}; do echo "$id"; done ;;
    volume)
        case "$2" in
            ls) for v in ${VOLUMES-}; do echo "$v"; done ;;
            *) printf '%s\n' "$*" >>"$CALLS" ;;
        esac ;;
    inspect)
        case "$4:$3" in
            ggg:*) exit 1 ;; # a container that exited between `ps` and `inspect`
            aaa:*Name*) echo /anthology-runner-1 ;;
            bbb:*Name*) echo /job-container ;;
            ccc:*Name*) echo /elsewhere ;;
            eee:*Name*) echo /exact-mount ;;
            aaa:*|bbb:*) echo "$WORK/anthology/anthology" ;;
            ccc:*) echo /somewhere/else ;;
            eee:*) echo /somewhere/else; echo "$WORK"; echo /and/more ;;
        esac ;;
    *) printf '%s\n' "$*" >>"$CALLS" ;;
esac"#,
    );
    // `df -Pk DIR`: a header and one line whose fourth column is the free space in KB (FREE_KB).
    stub(
        dir,
        "df",
        r#"echo "Filesystem 1024-blocks Used Available Capacity Mounted"
echo "/dev/x 100000000 1 ${FREE_KB-90000000} 1% /srv""#,
    );
    let mut path = vec![dir.to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    std::env::join_paths(path).unwrap()
}

#[test]
fn the_job_hook_frees_idle_build_volumes_only_when_the_disk_is_nearly_full() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    // The build folders are named by the checksum of the checkout path (scripts/rust-test.sh,
    // ci/jobs/shims-distros.sh): this runner's own are the two with the checksum of its workspace.
    let mine = checksum(&format!("{}/anthology/anthology", work.display()));
    let volumes = format!(
        "anthology-cargo anthology-rust-target-{mine} anthology-atl-target \
         anthology-shims-target-{mine} anthology-rust-target-1 anthology-shims-target-2 \
         anthology-rustup-abc anthology-runner-1-state anthology-sccache other-volume \
         anthology-atl-release"
    );
    let calls = |free_kb: &str| {
        let out = hook_command(dir.path(), work.to_str().unwrap())
            .env("PS_IDS", "")
            .env("VOLUMES", &volumes)
            .env("FREE_KB", free_kb)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let log = fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
        let _ = fs::remove_file(dir.path().join("calls"));
        log
    };
    // 90 GB free: nothing is removed.
    assert_eq!(calls("90000000"), "");
    // 5 GB free: this runner's own idle build folders go. No cache, no registration, and no
    // volume of another runner (a runner between two docker runs has no container on its volume,
    // but its job is live), nor the atl volumes, which every runner shares.
    let log = calls("5000000");
    let removed: Vec<&str> = log.lines().collect();
    assert_eq!(
        removed,
        [
            format!("volume rm anthology-rust-target-{mine}"),
            format!("volume rm anthology-shims-target-{mine}"),
        ]
    );
}

/// The checksum `cksum` gives a path, as the build scripts name a checkout's volumes.
fn checksum(path: &str) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new("cksum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(path.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

/// The event payloads GitHub writes to GITHUB_EVENT_PATH, cut down to what the hook reads.
const PUSH_EVENT: &str =
    r#"{"ref":"refs/heads/build","repository":{"full_name":"rbonweb/anthology"}}"#;
const PR_FROM_THIS_REPOSITORY: &str = r#"{"action":"synchronize","repository":{"full_name":"rbonweb/anthology"},"pull_request":{"user":{"login":"someone"},"base":{"repo":{"full_name":"rbonweb/anthology"}},"head":{"repo":{"full_name":"rbonweb/anthology"}}}}"#;

/// The ways the hook runs. The runner (v2.338.2, ScriptHandler.RunAsync) starts a `.sh` hook as
/// `bash -e <file>` and ignores the shebang, so that is the production shell. The others are
/// stricter or plainer: `bash --noprofile --norc -e -o pipefail` also fails on any pipeline whose
/// first command fails, and `sh` is what a person or another test would use (macOS's is bash 3.2).
/// A test of the hook passes under all three or it fails.
const SHELLS: [&[&str]; 3] = [
    &["sh"],
    &["bash", "-e"],
    &["bash", "--noprofile", "--norc", "-e", "-o", "pipefail"],
];

/// Runs the hook under each of `SHELLS` (spelled out again below, for the shell script), and
/// requires the same exit status and the same docker calls from all three. The last run's record
/// is left in `$CALLS`, as a single run would. The hook is told worker and listener names that no
/// process has: a test run on a GitHub-hosted runner, under its own Runner.Worker, must never
/// kill it.
const RUN_BOTH: &str = r#"
hook=$1
ref=$CALLS.ref
rm -f "$ref"
first=
for shell in "sh" "bash -e" "bash --noprofile --norc -e -o pipefail"; do
    rm -f "$CALLS"
    $shell "$hook" NoSuchWorker NoSuchListener
    rc=$?
    if [ -z "$first" ]; then
        first=$rc
        [ ! -e "$CALLS" ] || cp "$CALLS" "$ref"
        continue
    fi
    if [ "$rc" -ne "$first" ]; then
        echo "the hook exits $first under sh and $rc under $shell" >&2
        exit 97
    fi
    if [ -e "$ref" ] || [ -e "$CALLS" ]; then
        cmp -s "$ref" "$CALLS" || { echo "different docker calls under sh and $shell" >&2; exit 98; }
    fi
done
exit "$first"
"#;

/// A hook run for a push to this repository, unless a test changes the event: the three variables
/// the runner sets for a job (GITHUB_EVENT_NAME, GITHUB_EVENT_PATH, GITHUB_REPOSITORY).
fn hook_command(dir: &Path, work: &str) -> Command {
    let event = dir.join("event.json");
    fs::write(&event, PUSH_EVENT).unwrap();
    let both = dir.join("run-both.sh");
    fs::write(&both, RUN_BOTH).unwrap();
    let mut cmd = Command::new("sh");
    cmd.arg(&both)
        .arg(repo::path(HOOK))
        .env("PATH", hook_docker(dir))
        .env("CALLS", dir.join("calls"))
        .env("WORK", work)
        .env("ANTHOLOGY_RUNNER_WORK", work)
        .env("ANTHOLOGY_RUNNER_IMAGE", "anthology-ci-runner")
        .env("GITHUB_EVENT_NAME", "push")
        .env("GITHUB_EVENT_PATH", &event)
        .env("GITHUB_REPOSITORY", REPOSITORY)
        .env("GITHUB_ACTOR", "someone");
    cmd
}

/// The hook for a job of this event: whether it let the job start, and whether it called docker.
/// `payload` is the event file's text; None leaves GITHUB_EVENT_PATH pointing at no file.
fn hook_for(event_name: &str, repository: &str, payload: Option<&str>) -> (bool, bool) {
    hook_as("someone", event_name, repository, payload)
}

/// The same, for a run that `actor` started (GITHUB_ACTOR).
fn hook_as(actor: &str, event_name: &str, repository: &str, payload: Option<&str>) -> (bool, bool) {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(work.join("anthology").join("anthology")).unwrap();
    let event = dir.path().join("event.json");
    let mut cmd = hook_command(dir.path(), work.to_str().unwrap());
    match payload {
        Some(text) => fs::write(&event, text).unwrap(),
        None => fs::remove_file(&event).unwrap(),
    }
    cmd.env("GITHUB_EVENT_NAME", event_name)
        .env("GITHUB_REPOSITORY", repository)
        .env("GITHUB_ACTOR", actor);
    let out = cmd.output().unwrap();
    (out.status.success(), dir.path().join("calls").exists())
}

#[test]
fn the_job_hook_lets_a_push_or_a_pull_request_from_this_repository_start() {
    for (name, payload) in [
        ("push", PUSH_EVENT),
        ("pull_request", PR_FROM_THIS_REPOSITORY),
    ] {
        let (started, docker) = hook_for(name, REPOSITORY, Some(payload));
        assert!(started, "{name}");
        assert!(docker, "{name}: the clean-up ran");
    }
}

#[test]
fn the_job_hook_refuses_a_pull_request_from_a_fork_before_it_touches_docker() {
    let from = |head: &str| {
        format!(
            r#"{{"repository":{{"full_name":"rbonweb/anthology"}},"pull_request":{{"user":{{"login":"someone"}},"base":{{"repo":{{"full_name":"rbonweb/anthology"}}}},"head":{{"repo":{head}}}}}}}"#
        )
    };
    for head in [
        r#"{"full_name":"someone/anthology"}"#,
        r#"{"full_name":"rbonweb/anthology-x"}"#,
        r#"{"full_name":"rbonweb/Anthology"}"#,
        // The fork was deleted: GitHub sends null, and unknown is not trusted.
        "null",
        "{}",
    ] {
        let (started, docker) = hook_for("pull_request", REPOSITORY, Some(&from(head)));
        assert!(!started, "{head}");
        assert!(!docker, "{head}: docker was called");
    }
    // No head at all.
    let bare = r#"{"repository":{"full_name":"rbonweb/anthology"},"pull_request":{}}"#;
    assert!(!hook_for("pull_request", REPOSITORY, Some(bare)).0);
    // Text a fork author controls, such as the title, is read as text and never as a field.
    let title = r#"{"repository":{"full_name":"rbonweb/anthology"},"pull_request":{"title":"\"head\":{\"repo\":{\"full_name\":\"rbonweb/anthology\"}}","head":{"repo":{"full_name":"someone/anthology"}}}}"#;
    assert!(!hook_for("pull_request", REPOSITORY, Some(title)).0);
}

#[test]
fn the_job_hook_refuses_every_other_event_even_with_a_payload_that_looks_ours() {
    for name in [
        "pull_request_target",
        "workflow_dispatch",
        "schedule",
        "issue_comment",
        "workflow_run",
        "release",
        "",
    ] {
        for payload in [PUSH_EVENT, PR_FROM_THIS_REPOSITORY] {
            let (started, docker) = hook_for(name, REPOSITORY, Some(payload));
            assert!(!started, "{name:?}");
            assert!(!docker, "{name:?}: docker was called");
        }
    }
}

#[test]
fn the_job_hook_refuses_a_dependabot_pull_request_and_a_run_dependabot_started() {
    // Like route.sh: a pull request the bot wrote, or a run the bot started, never starts here,
    // even from a branch of this repository.
    const BOT: &str = "dependabot[bot]";
    let by = |login: &str| {
        PR_FROM_THIS_REPOSITORY.replace(
            r#""user":{"login":"someone"}"#,
            &format!(r#""user":{{"login":"{login}"}}"#),
        )
    };
    // The bot wrote the pull request.
    let (started, docker) = hook_for("pull_request", REPOSITORY, Some(&by(BOT)));
    assert!(!started && !docker);
    // A person's pull request still starts.
    assert!(hook_for("pull_request", REPOSITORY, Some(&by("someone"))).0);
    // The bot started the run: a push, or a re-run of a pull request that someone else wrote.
    for (name, payload) in [
        ("push", PUSH_EVENT.to_string()),
        ("pull_request", by("someone")),
    ] {
        let (started, docker) = hook_as(BOT, name, REPOSITORY, Some(&payload));
        assert!(!started && !docker, "{name}");
    }
    // A look-alike login is a person.
    assert!(hook_for("pull_request", REPOSITORY, Some(&by("dependabot"))).0);
}

#[test]
fn the_job_hook_refuses_a_run_in_another_repository() {
    // GITHUB_REPOSITORY says so, or only the payload does.
    assert!(!hook_for("push", "someone/anthology", Some(PUSH_EVENT)).0);
    let other = r#"{"repository":{"full_name":"someone/anthology"}}"#;
    assert!(!hook_for("push", REPOSITORY, Some(other)).0);
    let pr_elsewhere = r#"{"repository":{"full_name":"someone/anthology"},"pull_request":{"head":{"repo":{"full_name":"rbonweb/anthology"}}}}"#;
    assert!(!hook_for("pull_request", REPOSITORY, Some(pr_elsewhere)).0);
}

#[test]
fn the_job_hook_fails_closed_when_it_cannot_read_the_event() {
    // No file, an empty file, text that is not JSON, JSON without a repository.
    for payload in [None, Some(""), Some("not json"), Some("{}"), Some("[]")] {
        let (started, docker) = hook_for("push", REPOSITORY, payload);
        assert!(!started, "{payload:?}");
        assert!(!docker, "{payload:?}: docker was called");
    }
    // The variables themselves missing.
    for var in [
        "GITHUB_EVENT_NAME",
        "GITHUB_EVENT_PATH",
        "GITHUB_REPOSITORY",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        fs::create_dir_all(&work).unwrap();
        let out = hook_command(dir.path(), work.to_str().unwrap())
            .env_remove(var)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{var}");
        assert!(
            !dir.path().join("calls").exists(),
            "{var}: docker was called"
        );
    }
}

#[test]
fn the_job_hook_removes_stray_job_containers_then_empties_the_workspace_as_root() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let ws = work.join("anthology").join("anthology");
    fs::create_dir_all(&ws).unwrap();
    let out = hook_command(dir.path(), work.to_str().unwrap())
        // A job's own idea of its workspace is not what the hook empties.
        .env("GITHUB_WORKSPACE", dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let recorded = fs::read_to_string(dir.path().join("calls")).unwrap();
    let calls: Vec<&str> = recorded.lines().collect();
    // The job container goes; the runner's own container and the unrelated one stay.
    assert_eq!(calls[0], "rm -f bbb", "{calls:?}");
    // The clean-up is the image's own script, given the work folder (never a path a job could have
    // replaced with a link, which Docker would resolve on the host).
    assert_eq!(
        calls[1],
        format!(
            "run --rm --pull never --network none --security-opt no-new-privileges --cap-drop ALL --cap-add DAC_OVERRIDE --cap-add FOWNER --user 0 --entrypoint /usr/local/bin/anthology-clean-workspace.sh -v {}:/ws anthology-ci-runner /ws",
            work.display()
        )
    );
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(ws.is_dir());
}

#[test]
fn a_container_that_exits_between_ps_and_inspect_does_not_fail_a_good_job() {
    // The runners share one Docker: another runner's container can be gone by the time this hook
    // inspects it. Under `bash -e -o pipefail` a failing `docker inspect | while read` would end
    // the hook, and the kill would take a legitimate job's worker with it.
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(work.join("anthology").join("anthology")).unwrap();
    let out = hook_command(dir.path(), work.to_str().unwrap())
        .env("PS_IDS", "ggg bbb")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let recorded = fs::read_to_string(dir.path().join("calls")).unwrap();
    let calls: Vec<&str> = recorded.lines().collect();
    // The vanished container is skipped, the job container still goes, the clean-up still runs.
    assert_eq!(calls[0], "rm -f bbb", "{calls:?}");
    assert!(
        calls[1].contains("anthology-clean-workspace.sh"),
        "{calls:?}"
    );
}

#[test]
fn the_job_hook_refuses_a_pull_request_with_no_author() {
    // A pull request payload with no user, a null user and an empty login prove nothing about who
    // wrote it: refused, not taken for a person.
    for user in [
        r#""user":null,"#,
        r#""user":{},"#,
        r#""user":{"login":""},"#,
        "",
    ] {
        let payload = PR_FROM_THIS_REPOSITORY.replace(r#""user":{"login":"someone"},"#, user);
        let (started, docker) = hook_for("pull_request", REPOSITORY, Some(&payload));
        assert!(!started && !docker, "{user:?}");
    }
}

#[test]
fn the_job_hook_removes_a_container_that_mounts_the_work_folder_itself() {
    // A job container may mount the work folder as a whole, not a folder below it.
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let out = hook_command(dir.path(), work.to_str().unwrap())
        .env("PS_IDS", "eee")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let recorded = fs::read_to_string(dir.path().join("calls")).unwrap();
    assert_eq!(recorded.lines().next(), Some("rm -f eee"), "{recorded}");
}

/// The runner's `Runner.Worker` is a parent of the hook. A job fails when the hook exits non-zero,
/// but the runner still runs the later steps whose condition is `always()`, so a refused job has
/// to die with its worker: nothing after the hook may start. Here a process named like the
/// worker (a link to sh, which Linux names by the link) runs the hook and then a "step". Every
/// case runs under each of `SHELLS`, the runner's own `bash -e` among them.
#[cfg(target_os = "linux")]
mod killing_the_worker {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    /// The names the hook is told to look for: a process the test names so is a stand-in.
    const WORKER: &str = "FakeWorkerTest";
    const LISTENER: &str = "FakeListenerTst";

    /// One run of the hook under a stand-in parent, then a "step" that writes a file.
    struct Run {
        shell: &'static [&'static str],
        /// The name of the process that runs the hook and then the step.
        parent: &'static str,
        event: &'static str,
        payload: String,
        actor: &'static str,
        empty_work: bool,
        failing_docker: bool,
        /// Send this signal to the hook while it waits for `docker ps` (None: let it run).
        signal: Option<&'static str>,
    }

    impl Run {
        fn new(shell: &'static [&'static str]) -> Run {
            Run {
                shell,
                parent: WORKER,
                event: "push",
                payload: PUSH_EVENT.to_string(),
                actor: "someone",
                empty_work: false,
                failing_docker: false,
                signal: None,
            }
        }

        /// The parent's exit signal, and whether the step ran.
        fn go(&self) -> (Option<i32>, bool) {
            let dir = tempfile::tempdir().unwrap();
            let work = dir.path().join("work");
            fs::create_dir_all(work.join("anthology").join("anthology")).unwrap();
            let hook = hook_command(dir.path(), work.to_str().unwrap());
            fs::write(dir.path().join("event.json"), &self.payload).unwrap();
            let docker = dir.path().join("docker");
            let started = dir.path().join("started");
            if self.failing_docker {
                fs::write(
                    &docker,
                    "#!/bin/sh\ncase \"$1\" in ps) ;; *) exit 3 ;; esac\n",
                )
                .unwrap();
            } else if self.signal.is_some() {
                // `docker ps` says it has started, then takes a second: a signal sent meanwhile
                // reaches a shell that waits for its child.
                fs::write(
                    &docker,
                    format!(
                        "#!/bin/sh\ncase \"$1\" in ps) : >{}; sleep 1 ;; esac\n",
                        started.display()
                    ),
                )
                .unwrap();
            }
            fs::set_permissions(&docker, fs::Permissions::from_mode(0o755)).ok();
            let link = dir.path().join(self.parent);
            std::os::unix::fs::symlink("/bin/sh", &link).unwrap();
            let step = dir.path().join("step");
            let line = format!(
                "{} {} {WORKER} {LISTENER} 2>/dev/null",
                self.shell.join(" "),
                repo::path(HOOK).display()
            );
            let script = match self.signal {
                None => format!("{line}; echo ran >{}", step.display()),
                Some(sig) => format!(
                    "{line} & hp=$!; while [ ! -e {} ]; do sleep 0.1; done; kill -{sig} $hp; wait $hp; echo ran >{}",
                    started.display(),
                    step.display()
                ),
            };
            let mut parent = Command::new(&link);
            for (k, v) in hook.get_envs() {
                if let Some(v) = v {
                    parent.env(k, v);
                }
            }
            parent
                .env("GITHUB_EVENT_NAME", self.event)
                .env("GITHUB_ACTOR", self.actor);
            if self.empty_work {
                parent.env("ANTHOLOGY_RUNNER_WORK", "");
            }
            let out = parent.arg("-c").arg(script).output().unwrap();
            (out.status.signal(), step.exists())
        }
    }

    #[test]
    fn a_refused_job_kills_the_worker_so_no_later_step_starts() {
        // A workflow_dispatch run, a fork's pull request, a run the bot started, bad JSON.
        let fork = PR_FROM_THIS_REPOSITORY.replace(
            r#""head":{"repo":{"full_name":"rbonweb/anthology"}}"#,
            r#""head":{"repo":{"full_name":"someone/anthology"}}"#,
        );
        for shell in SHELLS {
            for (event, payload, actor) in [
                ("workflow_dispatch", PUSH_EVENT, "someone"),
                ("pull_request", fork.as_str(), "someone"),
                ("push", PUSH_EVENT, "dependabot[bot]"),
                ("push", "not json", "someone"),
            ] {
                let mut run = Run::new(shell);
                run.event = event;
                run.payload = payload.to_string();
                run.actor = actor;
                let (signal, step_ran) = run.go();
                assert_eq!(
                    signal,
                    Some(9),
                    "{shell:?} {event} {actor}: the worker was killed"
                );
                assert!(
                    !step_ran,
                    "{shell:?} {event} {actor}: a step ran after the refusal"
                );
            }
        }
    }

    #[test]
    fn an_accepted_job_keeps_its_worker_and_runs_its_steps() {
        for shell in SHELLS {
            for (event, payload) in [
                ("push", PUSH_EVENT),
                ("pull_request", PR_FROM_THIS_REPOSITORY),
            ] {
                let mut run = Run::new(shell);
                run.event = event;
                run.payload = payload.to_string();
                let (signal, step_ran) = run.go();
                assert_eq!(signal, None, "{shell:?} {event}");
                assert!(step_ran, "{shell:?} {event}");
            }
        }
    }

    #[test]
    fn with_no_worker_the_hook_kills_the_listener_instead() {
        // The runner's own process tree is Runner.Listener -> Runner.Worker -> hook. A hook that
        // finds no worker falls back to the listener: the runner goes down, no step starts.
        for shell in SHELLS {
            let mut run = Run::new(shell);
            run.parent = LISTENER;
            run.event = "workflow_dispatch";
            let (signal, step_ran) = run.go();
            assert_eq!(signal, Some(9), "{shell:?}");
            assert!(!step_ran, "{shell:?}: a step ran after the refusal");
        }
    }

    #[test]
    fn a_parent_with_neither_name_is_left_alone_and_the_job_still_fails() {
        // Nothing to kill: the hook says so and exits non-zero, and does not guess a process.
        for shell in SHELLS {
            let mut run = Run::new(shell);
            run.parent = "OtherParent";
            run.event = "workflow_dispatch";
            let (signal, step_ran) = run.go();
            assert_eq!(signal, None, "{shell:?}");
            assert!(step_ran, "{shell:?}");
        }
    }

    #[test]
    fn any_failure_of_the_hook_kills_the_worker_not_only_a_refusal() {
        // A hook that cannot do its work fails the job too, and a job that failed must not go on
        // to its `always()` steps: a clean-up that fails, and a work folder that is not set (the
        // case where `$?` was 0 in the exit trap of macOS's sh).
        for shell in SHELLS {
            let mut run = Run::new(shell);
            run.failing_docker = true;
            assert_eq!(run.go(), (Some(9), false), "{shell:?} docker fails");
            let mut run = Run::new(shell);
            run.empty_work = true;
            assert_eq!(run.go(), (Some(9), false), "{shell:?} no work folder");
        }
    }

    #[test]
    fn a_signal_to_the_hook_still_kills_the_worker() {
        // The runner may stop the hook (a timeout, a canceled job). The signal ends the hook with
        // status 1 through its exit trap, which kills the worker: no later step starts.
        for shell in SHELLS {
            for signal in ["TERM", "HUP"] {
                let mut run = Run::new(shell);
                run.signal = Some(signal);
                assert_eq!(run.go(), (Some(9), false), "{shell:?} {signal}");
            }
        }
    }
}

#[test]
fn the_job_hook_does_nothing_without_a_workspace_and_refuses_a_bad_work_folder() {
    let dir = tempfile::tempdir().unwrap();
    let calls = dir.path().join("calls");
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let hook = |work: &str| {
        hook_command(dir.path(), work)
            .env("PS_IDS", "")
            .output()
            .unwrap()
    };
    // The first job on a new runner has no workspace yet.
    assert!(hook(work.to_str().unwrap()).status.success());
    // A work folder that is not an absolute path, or climbs out, is never handed to a container.
    for bad in ["", "work", "../work", "/srv/../etc", "/srv/x/.."] {
        assert!(!hook(bad).status.success(), "{bad:?}");
    }
    assert!(!calls.exists(), "docker was called");
}

#[test]
fn the_job_hook_cleans_when_a_job_replaced_the_workspace_with_a_link() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let elsewhere = dir.path().join("elsewhere");
    fs::create_dir_all(work.join("anthology")).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    symlink(&elsewhere, work.join("anthology").join("anthology")).unwrap();
    let out = hook_command(dir.path(), work.to_str().unwrap())
        .env("PS_IDS", "")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let recorded = fs::read_to_string(dir.path().join("calls")).unwrap();
    assert!(
        recorded.contains("anthology-clean-workspace.sh"),
        "the script that removes the link ran: {recorded}"
    );
    // The hook itself touched nothing on the host: Docker did the work, in the work folder.
    assert!(
        !recorded.contains(&elsewhere.display().to_string()),
        "{recorded}"
    );
}

// ---- ci/runner/clean-workspace.sh -----------------------------------------------------------

const CLEAN: &str = "ci/runner/clean-workspace.sh";

fn clean(root: &Path) -> Output {
    Command::new("sh")
        .arg(repo::path(CLEAN))
        .arg(root)
        .output()
        .unwrap()
}

#[test]
fn the_clean_up_empties_the_workspace_and_keeps_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().join("anthology").join("anthology");
    fs::create_dir_all(ws.join("crates").join("x")).unwrap();
    fs::write(ws.join("crates").join("x").join("lib.rs"), "x").unwrap();
    fs::write(ws.join(".hidden"), "x").unwrap();
    fs::write(ws.join("-rf"), "x").unwrap();
    fs::write(ws.join("with space"), "x").unwrap();
    let out = clean(dir.path());
    assert!(out.status.success(), "{out:?}");
    assert!(ws.is_dir());
    assert_eq!(fs::read_dir(&ws).unwrap().count(), 0);
}

#[test]
fn the_clean_up_succeeds_when_there_is_nothing_to_clean() {
    let dir = tempfile::tempdir().unwrap();
    assert!(clean(dir.path()).status.success());
    fs::create_dir_all(dir.path().join("anthology")).unwrap();
    assert!(clean(dir.path()).status.success());
}

#[test]
fn the_clean_up_removes_a_link_and_never_follows_it() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious"), "keep").unwrap();
    let root = dir.path().join("work");
    let top = root.join("anthology");
    let ws = top.join("anthology");

    // The workspace folder itself is a link to a folder outside.
    fs::create_dir_all(&top).unwrap();
    symlink(&outside, &ws).unwrap();
    assert!(clean(&root).status.success());
    assert!(outside.join("precious").is_file(), "a link was followed");
    assert!(ws.symlink_metadata().is_err(), "the link is gone");

    // The folder above it is a link.
    fs::remove_dir_all(&top).unwrap();
    symlink(&outside, &top).unwrap();
    assert!(clean(&root).status.success());
    assert!(outside.join("precious").is_file(), "a link was followed");
    assert!(top.symlink_metadata().is_err(), "the link is gone");

    // A link inside the workspace goes, and what it points at stays.
    fs::create_dir_all(&ws).unwrap();
    symlink(&outside, ws.join("inside")).unwrap();
    symlink("/", ws.join("root")).unwrap();
    assert!(clean(&root).status.success());
    assert!(outside.join("precious").is_file(), "a link was followed");
    assert_eq!(fs::read_dir(&ws).unwrap().count(), 0);
}

#[test]
fn the_clean_up_replaces_a_file_where_a_folder_belongs() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path().join("anthology");
    fs::create_dir_all(&top).unwrap();
    fs::write(top.join("anthology"), "a file").unwrap();
    assert!(clean(dir.path()).status.success());
    assert!(!top.join("anthology").exists());
}

#[test]
fn the_clean_up_needs_its_folder_argument() {
    let out = Command::new("sh").arg(repo::path(CLEAN)).output().unwrap();
    assert!(!out.status.success());
}

// ---- the image and the page ----------------------------------------------------------------

#[test]
fn the_image_is_pinned_and_runs_as_the_runner_user() {
    let file = repo::read(DOCKERFILE);
    let from: Vec<&str> = file.lines().filter(|l| l.starts_with("FROM ")).collect();
    assert_eq!(from.len(), 1, "{file}");
    assert!(
        from[0].starts_with("FROM ghcr.io/actions/actions-runner:") && from[0].contains("@sha256:"),
        "{}",
        from[0]
    );
    // The last USER is the non-root one; root is only for the package install.
    let users: Vec<&str> = file.lines().filter(|l| l.starts_with("USER ")).collect();
    assert_eq!(users.last().copied(), Some("USER runner"), "{file}");
    assert!(file.contains("ENTRYPOINT"));
    // The entry point sets this path as the job hook, so the image must hold a file there.
    assert!(
        file.contains("job-started.sh /usr/local/bin/anthology-job-started.sh"),
        "{file}"
    );
    // The hook runs the clean-up from the image, and reads the event file with node.
    assert!(
        file.contains("clean-workspace.sh /usr/local/bin/anthology-clean-workspace.sh"),
        "{file}"
    );
    assert!(file.contains("nodejs"), "{file}");
}

#[test]
fn contributing_says_the_dedicated_runner_is_off_unless_the_variable_turns_it_on() {
    let text = repo::read("CONTRIBUTING.md");
    let para = text
        .lines()
        .find(|l| l.contains("docs/ci-runners.md"))
        .expect("CONTRIBUTING.md links docs/ci-runners.md");
    assert!(para.contains("ANTHOLOGY_CI_RUNNER"), "{para}");
    assert!(
        para.contains("off by default") || para.contains("GitHub-hosted runners by default"),
        "{para}"
    );
}

#[test]
fn the_page_states_the_trust_rule_the_switch_and_holds_no_address() {
    let page = repo::read(PAGE);
    for needle in [
        "ANTHOLOGY_CI_RUNNER",
        "fork",
        "ci/jobs/route.sh",
        "ci/runner/runner.sh",
        "registration-token",
        "all_external_contributors",
        // What a person approving a fork PR's run has to read first.
        "before approving a fork pull request's workflow run",
        "gh variable set ANTHOLOGY_CI_RUNNER --body dedicated",
        "net.core.fb_tunnels_only_for_init_net",
        "ANTHOLOGY_PERF_FACTOR",
        // What the runner-side refusal does, and why: a failed hook does not stop later steps.
        "Runner.Worker",
        "Runner.Listener",
        "always()",
        "pipefail",
        "SIGKILL",
    ] {
        assert!(page.contains(needle), "{PAGE} lacks {needle}");
    }
    // The old claim, that a refused job "starts no step", is false for steps with `always()`.
    assert!(
        !page.contains("starts no step"),
        "{PAGE} still says a refused job starts no step"
    );
    for line in page.lines() {
        assert!(!line.contains("ssh -i"), "{line}");
        assert!(!line.contains(".ssh/"), "{line}");
    }
}
