//! The Claude Code engine: run settings, command line, worker environment and process control,
//! against a fake `claude` (`tests/data/fake-claude.sh`) that records what it was given.
//!
//! The fake reads two things from the worker's environment, both names the engine passes on:
//! `TMPDIR` is the capture folder and `HOME` holds the key file. The key is a canary: a value that
//! must show up nowhere but in that key file.

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_helper::claude::{
    ClaudeCodeEngine, EXPECTED_API_KEY_SOURCE, argv, find_claude, worker_env,
};
use anthology_helper::engine_standin::{Engine, EngineJob, EngineRun, Event, Next};
use anthology_helper::filter::Filter;
use anthology_helper::pairing::{CONSOLE_URL, Endpoint, GO_URL};
use anthology_helper::settings::{EMPTIED_VARS, run_settings, write_settings};
use anthology_pycompat::json::{self, Map, Value};

const CANARY: &str = "canary-key-7f3a9c41";

/// The tools the helper always switches off besides the filter's own list (ruling R4).
const R4_TOOLS: [&str; 14] = [
    "Task",
    "Agent",
    "CronCreate",
    "CronDelete",
    "CronList",
    "EnterWorktree",
    "ExitWorktree",
    "ListAgents",
    "Monitor",
    "ReportFindings",
    "ScheduleWakeup",
    "SendMessage",
    "TaskStop",
    "Workflow",
];

fn fake_claude() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/fake-claude.sh")
}

/// A scratch world: a home with the key file, a capture folder, a run folder, a job folder, a
/// Claude config folder and a key-helper script that prints the key.
struct Rig {
    t: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let rig = Rig {
            t: tempfile::tempdir().unwrap(),
        };
        for d in [
            "cap",
            "run",
            "job",
            "cfg",
            "keyhelpers",
            "home/.config/anthology-helper",
        ] {
            fs::create_dir_all(rig.p(d)).unwrap();
        }
        let key_dir = rig.p("home/.config/anthology-helper");
        fs::set_permissions(&key_dir, fs::Permissions::from_mode(0o700)).unwrap();
        let key_file = key_dir.join("test.env");
        fs::write(&key_file, format!("OPENCODE_API_KEY={CANARY}\n")).unwrap();
        fs::set_permissions(&key_file, fs::Permissions::from_mode(0o600)).unwrap();
        rig.key_helper_at(&rig.p("keyhelpers/run1.sh"));
        rig
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.t.path().join(rel)
    }

    /// Writes a key-helper script at `at`: it prints the key and nothing else.
    fn key_helper_at(&self, at: &Path) {
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        let key_file = self.p("home/.config/anthology-helper/test.env");
        let body = format!(
            "#!/bin/sh\nsed -n 's/^OPENCODE_API_KEY=//p' '{}'\n",
            key_file.display()
        );
        fs::write(at, body).unwrap();
        fs::set_permissions(at, fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// The caller's environment as a test process has it, plus what the fake needs and the
    /// secrets a worker must never see.
    fn parent(&self) -> Env {
        Env::from_process()
            .with("HOME", self.p("home").to_str().unwrap())
            .with("TMPDIR", self.p("cap").to_str().unwrap())
            .with("CLAUDE_CONFIG_DIR", self.p("cfg").to_str().unwrap())
            .with("ANTHROPIC_AUTH_TOKEN", "parent-secret-auth")
            .with("CLAUDE_CODE_OAUTH_TOKEN", "parent-secret-oauth")
            .with("ANTHROPIC_API_KEY", "parent-secret-api")
            .with("ANTHROPIC_BASE_URL", "https://gateway.example.test")
            .with("MY_SECRET", "parent-secret-mine")
            .with("ANTHOLOGY_HOST_MODE", "full")
    }

    fn engine(&self) -> ClaudeCodeEngine {
        ClaudeCodeEngine {
            claude: fake_claude(),
            parent: self.parent(),
        }
    }

    fn job(&self, endpoint: Endpoint, model_id: &str, mode: &str) -> EngineJob {
        let folder = self.p("job");
        let glob = format!("//{}/**", folder.display());
        let rules = vec![
            format!("Read({glob})"),
            format!("Edit({glob})"),
            format!("Write({glob})"),
        ];
        EngineJob {
            folder,
            run_dir: self.p("run"),
            endpoint,
            model_id: model_id.to_string(),
            brief: format!("{mode}\nChange the greeting.\n"),
            filter: Filter {
                allowed_tools: rules.clone(),
                disallowed_tools: vec!["WebFetch".to_string(), "WebSearch".to_string()],
                allow_rules: rules,
                deny_rules: vec!["Read(**/.env)".to_string(), "Bash(git:*)".to_string()],
            },
            mcp_config: None,
            key_helper: self.p("keyhelpers/run1.sh"),
            log: self.p("run/log.jsonl"),
        }
    }

    fn captured(&self, name: &str) -> String {
        fs::read_to_string(self.p("cap").join(name)).unwrap()
    }

    fn captured_settings(&self) -> Value {
        json::loads(&self.captured("settings.json")).unwrap()
    }

    fn captured_pid(&self, name: &str) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Ok(s) = fs::read_to_string(self.p("cap").join(name))
                && let Ok(n) = s.trim().parse()
            {
                return n;
            }
            assert!(Instant::now() < deadline, "the fake never wrote {name}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Reads the run to its end: every event, then the exit code.
fn drain(run: &mut dyn EngineRun) -> (Vec<Event>, i32) {
    let mut events = Vec::new();
    loop {
        match run.next(Duration::from_secs(20)) {
            Next::Event(e) => events.push(e),
            Next::Ended(code) => return (events, code),
            Next::Silent => panic!("the worker went silent"),
        }
    }
}

fn run_to_end(rig: &Rig, job: &EngineJob) -> (Vec<Event>, i32) {
    let mut run = rig.engine().start(job).unwrap();
    drain(run.as_mut())
}

fn args_of(rig: &Rig) -> Vec<String> {
    rig.captured("argv").lines().map(str::to_string).collect()
}

fn value_after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let i = args.iter().position(|a| a == flag).unwrap();
    &args[i + 1]
}

fn settings_env(v: &Value) -> &Map {
    v.as_object()
        .unwrap()
        .get("env")
        .and_then(Value::as_object)
        .unwrap()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

/// Whether process `pid` still runs: a zombie waiting to be reaped counts as gone.
fn alive(pid: u32) -> bool {
    if let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) {
        let after = stat.rsplit(')').next().unwrap_or("");
        return !after.trim_start().starts_with('Z');
    }
    let out = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let state = String::from_utf8_lossy(&out.stdout);
    !state.trim().is_empty() && !state.trim().starts_with('Z')
}

fn gone_within(pid: u32, secs: u64) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    !alive(pid)
}

/// Every file under `dir`, as (path, bytes).
fn files_below(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(files_below(&path));
        } else {
            let bytes = fs::read(&path).unwrap();
            out.push((path, bytes));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn the_command_line_has_no_caps_and_no_forbidden_flags() {
    for (endpoint, model) in [
        (Endpoint::Console, "p1/claude-haiku-5-5"),
        (Endpoint::Go, "glm-5.3-flash"),
    ] {
        let rig = Rig::new();
        let mut job = rig.job(endpoint, model, "MODE:ok");
        if endpoint == Endpoint::Console {
            let mcp = rig.p("run/mcp.json");
            fs::write(&mcp, "{\"mcpServers\":{}}").unwrap();
            job.mcp_config = Some(mcp);
        }
        run_to_end(&rig, &job);
        let args = args_of(&rig);

        assert_eq!(args[0], "-p");
        assert_eq!(value_after(&args, "--model"), model);
        assert_eq!(value_after(&args, "--output-format"), "stream-json");
        for flag in [
            "--verbose",
            "--no-session-persistence",
            "--strict-mcp-config",
            "--disable-slash-commands",
        ] {
            assert!(args.iter().any(|a| a == flag), "{flag} is missing");
        }
        assert_eq!(
            value_after(&args, "--settings"),
            rig.p("run/settings.json").to_str().unwrap()
        );
        assert_eq!(
            args.iter().any(|a| a == "--mcp-config"),
            endpoint == Endpoint::Console
        );
        if endpoint == Endpoint::Console {
            assert_eq!(
                value_after(&args, "--mcp-config"),
                rig.p("run/mcp.json").to_str().unwrap()
            );
        }
        for forbidden in [
            "--max-turns",
            "--max-budget-usd",
            "--bare",
            "--setting-sources",
            "--permission-mode",
            "--dangerously-skip-permissions",
            "--allow-dangerously-skip-permissions",
        ] {
            assert!(!args.iter().any(|a| a == forbidden), "{forbidden} is set");
        }

        let allowed: Vec<&str> = value_after(&args, "--allowedTools").split(',').collect();
        assert_eq!(allowed, job.filter.allowed_tools);
        let denied: Vec<&str> = value_after(&args, "--disallowedTools").split(',').collect();
        for tool in R4_TOOLS.iter().chain(&["WebFetch", "WebSearch", "Skill"]) {
            assert!(denied.contains(tool), "{tool} is not disallowed");
        }
        // The brief goes on stdin, never into the command line.
        assert!(!args.iter().any(|a| a.contains("Change the greeting")));
        assert!(rig.captured("stdin").contains("Change the greeting."));
    }
}

#[test]
fn every_model_variable_carries_the_prefixed_id() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    run_to_end(&rig, &job);
    let settings = rig.captured_settings();
    let env = settings_env(&settings);
    for var in [
        "ANTHROPIC_MODEL",
        "ANTHROPIC_SMALL_FAST_MODEL",
        "ANTHROPIC_DEFAULT_HAIKU_MODEL",
        "ANTHROPIC_DEFAULT_SONNET_MODEL",
        "ANTHROPIC_DEFAULT_OPUS_MODEL",
    ] {
        assert_eq!(
            env.get(var).and_then(Value::as_str),
            Some("p1/claude-haiku-5-5"),
            "{var}"
        );
    }
    assert_eq!(
        env.get("ANTHROPIC_BASE_URL").and_then(Value::as_str),
        Some(CONSOLE_URL)
    );
    assert_eq!(
        value_after(&args_of(&rig), "--model"),
        "p1/claude-haiku-5-5"
    );
}

#[test]
fn a_go_run_sends_the_bare_name_to_the_go_url() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Go, "glm-5.3-flash", "MODE:ok");
    run_to_end(&rig, &job);
    let settings = rig.captured_settings();
    let env = settings_env(&settings);
    assert_eq!(
        env.get("ANTHROPIC_BASE_URL").and_then(Value::as_str),
        Some(GO_URL)
    );
    for var in ["ANTHROPIC_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL"] {
        assert_eq!(env.get(var).and_then(Value::as_str), Some("glm-5.3-flash"));
    }
    assert_eq!(value_after(&args_of(&rig), "--model"), "glm-5.3-flash");
}

#[test]
fn a_user_gateway_in_settings_is_overridden_by_the_run_settings() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    run_to_end(&rig, &job);
    let settings = rig.captured_settings();
    let env = settings_env(&settings);

    assert_eq!(EMPTIED_VARS.len(), 24);
    for var in [
        "ANTHROPIC_AUTH_TOKEN",
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "AWS_BEARER_TOKEN_BEDROCK",
        "ANTHROPIC_CUSTOM_HEADERS",
    ] {
        assert!(EMPTIED_VARS.contains(&var), "{var} is not in EMPTIED_VARS");
    }
    for var in EMPTIED_VARS {
        assert_eq!(env.get(var).and_then(Value::as_str), Some(""), "{var}");
    }
    assert_eq!(
        env.get("ANTHROPIC_BASE_URL").and_then(Value::as_str),
        Some(CONSOLE_URL)
    );
    for (var, want) in [
        ("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"),
        ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
        ("ENABLE_TOOL_SEARCH", "true"),
        ("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1"),
    ] {
        assert_eq!(env.get(var).and_then(Value::as_str), Some(want), "{var}");
    }
    // The key helper is the only credential in the settings, and it is a path.
    let helper = settings
        .as_object()
        .unwrap()
        .get("apiKeyHelper")
        .and_then(Value::as_str)
        .unwrap();
    assert_eq!(helper, rig.p("keyhelpers/run1.sh").to_str().unwrap());
    // The parent's own gateway never reached the worker either.
    assert!(!rig.captured("env").contains("gateway.example.test"));
}

#[test]
fn the_run_settings_hold_the_filter_rules_and_the_always_denied_tools() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    let v = run_settings(&job);
    let perms = v.as_object().unwrap().get("permissions").unwrap();
    let perms = perms.as_object().unwrap();
    assert_eq!(strings(perms.get("allow").unwrap()), job.filter.allow_rules);
    let deny = strings(perms.get("deny").unwrap());
    for rule in &job.filter.deny_rules {
        assert!(deny.contains(rule), "{rule}");
    }
    for tool in R4_TOOLS.iter().chain(&["WebFetch", "WebSearch", "Skill"]) {
        assert!(deny.iter().any(|d| d == tool), "{tool} is not denied");
    }
    let mut seen = deny.clone();
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), deny.len(), "a deny rule is listed twice");
}

#[test]
fn a_skill_the_filter_allows_is_not_denied_wholesale() {
    let rig = Rig::new();
    let mut job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    job.filter.allow_rules.push("Skill(review)".to_string());
    let v = run_settings(&job);
    let perms = v.as_object().unwrap().get("permissions").unwrap();
    let deny = strings(perms.as_object().unwrap().get("deny").unwrap());
    assert!(!deny.iter().any(|d| d == "Skill"));
}

#[test]
fn a_parent_secret_never_reaches_the_worker() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    run_to_end(&rig, &job);
    let env = rig.captured("env");
    for name in [
        "ANTHROPIC_AUTH_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_BASE_URL",
        "MY_SECRET",
        "ANTHOLOGY_HOST_MODE",
    ] {
        assert!(
            !env.lines().any(|l| l.starts_with(&format!("{name}="))),
            "{name} reached the worker"
        );
    }
    assert!(!env.contains("parent-secret"));
    for line in [
        "ENABLE_TOOL_SEARCH=true",
        "CLAUDE_CODE_SKIP_PROMPT_HISTORY=1",
        "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1",
    ] {
        assert!(env.lines().any(|l| l == line), "{line} is missing");
    }
    assert!(env.lines().any(|l| l.starts_with("HOME=")));
    assert!(env.lines().any(|l| l.starts_with("PATH=")));

    // The test process has its own environment (cargo sets a dozen variables at least): none of
    // it may reach the worker. Only the listed names, the three the engine adds, and what the
    // fake's own shell makes up.
    let allowed = [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "TMPDIR",
        "LANG",
        "LC_ALL",
        "CLAUDE_CONFIG_DIR",
        "DOCKER_HOST",
        "DOCKER_CONTEXT",
        "ENABLE_TOOL_SEARCH",
        "CLAUDE_CODE_SKIP_PROMPT_HISTORY",
        "CLAUDE_CODE_SUBPROCESS_ENV_SCRUB",
        "PWD",
        "OLDPWD",
        "SHLVL",
        "_",
    ];
    let names: Vec<&str> = env
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(name, _)| name)
        .filter(|name| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect();
    let process_names: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| !allowed.contains(&k.as_str()))
        .collect();
    assert!(
        !process_names.is_empty(),
        "the test process has no variable of its own to leak"
    );
    for name in &names {
        assert!(
            allowed.contains(name),
            "{name} reached the worker from the test process"
        );
    }
}

#[test]
fn the_worker_environment_keeps_only_the_listed_names_and_absolute_path_entries() {
    let parent = Env::default()
        .with("PATH", "/usr/bin::bin:/opt/x:.")
        .with("HOME", "/home/u")
        .with("USER", "u")
        .with("LOGNAME", "u")
        .with("SHELL", "/bin/sh")
        .with("TMPDIR", "/tmp")
        .with("LANG", "C")
        .with("LC_ALL", "C")
        .with("CLAUDE_CONFIG_DIR", "/cfg")
        .with("DOCKER_HOST", "unix:///d.sock")
        .with("DOCKER_CONTEXT", "ctx")
        .with("FOO", "1")
        .with("ANTHOLOGY_HOST_MODE", "full");
    let got = worker_env(&parent);
    assert_eq!(got.get("PATH"), Some("/usr/bin:/opt/x"));
    for (k, v) in [
        ("HOME", "/home/u"),
        ("USER", "u"),
        ("LOGNAME", "u"),
        ("SHELL", "/bin/sh"),
        ("TMPDIR", "/tmp"),
        ("LANG", "C"),
        ("LC_ALL", "C"),
        ("CLAUDE_CONFIG_DIR", "/cfg"),
        ("DOCKER_HOST", "unix:///d.sock"),
        ("DOCKER_CONTEXT", "ctx"),
        ("ENABLE_TOOL_SEARCH", "true"),
        ("CLAUDE_CODE_SKIP_PROMPT_HISTORY", "1"),
        ("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", "1"),
    ] {
        assert_eq!(got.get(k), Some(v), "{k}");
    }
    assert_eq!(got.get("FOO"), None);
    assert_eq!(got.get("ANTHOLOGY_HOST_MODE"), None);
    // A name that is unset stays unset.
    assert_eq!(worker_env(&Env::default()).get("HOME"), None);
}

#[test]
fn the_canary_key_is_in_no_arg_env_file_or_log() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    run_to_end(&rig, &job);

    // The scan can see: the key file holds the canary.
    let key_file = fs::read(rig.p("home/.config/anthology-helper/test.env")).unwrap();
    assert!(contains(&key_file, CANARY));

    let mut scanned = 0;
    for dir in ["cap", "run", "keyhelpers"] {
        for (path, bytes) in files_below(&rig.p(dir)) {
            scanned += 1;
            assert!(
                !contains(&bytes, CANARY),
                "the key is in {}",
                path.display()
            );
        }
    }
    assert!(scanned >= 8, "the scan saw only {scanned} files");
    let log = fs::read_to_string(rig.p("run/log.jsonl")).unwrap();
    assert_eq!(log.lines().count(), 3, "the log holds the stream");
    assert!(log.contains("\"apiKeySource\":\"apiKeyHelper\""));
}

#[test]
fn the_expected_api_key_source_is_the_measured_one() {
    // Task 1 and Task 2 measured it, fake and live: the init event shows `apiKeyHelper`.
    assert_eq!(EXPECTED_API_KEY_SOURCE, "apiKeyHelper");
}

#[test]
fn the_settings_file_is_private_and_gone_after_the_run() {
    let rig = Rig::new();
    let mut job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    let mcp = rig.p("run/mcp.json");
    fs::write(&mcp, "{\"mcpServers\":{}}").unwrap();
    job.mcp_config = Some(mcp.clone());

    let mut run = rig.engine().start(&job).unwrap();
    let (_, code) = drain(run.as_mut());
    assert_eq!(code, 0);

    assert_eq!(rig.captured("settings.mode").trim(), "-rw-------");
    assert!(!rig.p("run/settings.json").exists());
    assert!(!mcp.exists());
    // The log stays: the caller reads it.
    assert!(rig.p("run/log.jsonl").exists());
}

#[test]
fn write_settings_makes_a_private_file_even_over_a_wider_one() {
    let rig = Rig::new();
    let at = rig.p("run/settings.json");
    fs::write(&at, "old").unwrap();
    fs::set_permissions(&at, fs::Permissions::from_mode(0o644)).unwrap();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    let written = write_settings(&rig.p("run"), &run_settings(&job)).unwrap();
    assert_eq!(written, at);
    assert_eq!(
        fs::metadata(&at).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let text = fs::read_to_string(&at).unwrap();
    assert!(json::loads(&text).is_ok());
    assert!(!text.contains("old"));
}

#[test]
fn the_key_helper_works_for_the_fake() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    run_to_end(&rig, &job);
    assert_eq!(rig.captured("helper").trim(), "helper-ok");
}

#[test]
fn a_key_helper_path_with_a_space_still_runs() {
    let rig = Rig::new();
    let spaced = rig.p("key helpers/run 1.sh");
    rig.key_helper_at(&spaced);
    let mut job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    job.key_helper = spaced;
    run_to_end(&rig, &job);
    assert_eq!(rig.captured("helper").trim(), "helper-ok");
}

#[test]
fn a_run_reports_each_stream_line_and_the_exit_code() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:fail");
    let (events, code) = run_to_end(&rig, &job);
    assert_eq!(events.len(), 3);
    assert_eq!(code, 3);
    // Asking again after the end gives the same answer.
    let mut run = rig.engine().start(&job).unwrap();
    let (_, first) = drain(run.as_mut());
    assert_eq!(run.next(Duration::from_millis(50)), Next::Ended(first));
}

#[test]
fn silence_is_reported_when_the_worker_says_nothing() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:hang");
    let mut run = rig.engine().start(&job).unwrap();
    // The first line of the stream arrives, then nothing.
    assert!(matches!(run.next(Duration::from_secs(20)), Next::Event(_)));
    let started = Instant::now();
    assert_eq!(run.next(Duration::from_millis(300)), Next::Silent);
    assert!(started.elapsed() >= Duration::from_millis(300));
    run.stop();
}

#[test]
fn stop_kills_the_whole_group() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:hang");
    let mut run = rig.engine().start(&job).unwrap();
    assert!(matches!(run.next(Duration::from_secs(20)), Next::Event(_)));
    let claude = rig.captured_pid("claude.pid");
    let child = rig.captured_pid("sleep.pid");
    assert!(alive(claude) && alive(child));

    run.stop();

    assert!(gone_within(claude, 5), "the worker is still alive");
    assert!(gone_within(child, 5), "the worker's child is still alive");
    assert!(!rig.p("run/settings.json").exists());
    assert!(matches!(
        run.next(Duration::from_millis(50)),
        Next::Ended(_)
    ));
}

#[test]
fn dropping_a_run_stops_it() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:hang");
    let mut run = rig.engine().start(&job).unwrap();
    assert!(matches!(run.next(Duration::from_secs(20)), Next::Event(_)));
    let claude = rig.captured_pid("claude.pid");
    let child = rig.captured_pid("sleep.pid");
    drop(run);
    assert!(gone_within(claude, 5));
    assert!(gone_within(child, 5));
}

#[test]
fn a_child_that_holds_the_pipe_does_not_hold_the_end() {
    let rig = Rig::new();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:orphan");
    let started = Instant::now();
    let (events, code) = run_to_end(&rig, &job);
    assert_eq!((events.len(), code), (3, 0));
    assert!(started.elapsed() < Duration::from_secs(15));
    let child = rig.captured_pid("sleep.pid");
    assert!(gone_within(child, 5), "the leftover child is still alive");
}

#[test]
fn a_missing_binary_is_an_error_and_leaves_no_settings_behind() {
    let rig = Rig::new();
    let engine = ClaudeCodeEngine {
        claude: rig.p("no-such-claude"),
        parent: rig.parent(),
    };
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    assert!(engine.start(&job).is_err());
    assert!(!rig.p("run/settings.json").exists());
}

/// The folder name Claude Code gives a working folder under `projects/`.
fn project_key(folder: &Path) -> String {
    folder
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

#[test]
fn the_empty_memory_folder_claude_makes_is_removed_with_its_parent() {
    let rig = Rig::new();
    // The job folder is reached through a link: Claude Code keys on the real path.
    let link = rig.p("joblink");
    symlink(rig.p("job"), &link).unwrap();
    let mut job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");
    job.folder = link;
    let key = project_key(&rig.p("job").canonicalize().unwrap());
    let projects = rig.p("cfg/projects");

    run_to_end(&rig, &job);

    assert!(!projects.join(&key).join("memory").exists());
    assert!(!projects.join(&key).exists());
}

#[test]
fn a_project_folder_that_was_there_before_stays() {
    let rig = Rig::new();
    let key = project_key(&rig.p("job").canonicalize().unwrap());
    let project = rig.p("cfg/projects").join(&key);
    fs::create_dir_all(&project).unwrap();
    fs::write(project.join("old.jsonl"), "{}").unwrap();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");

    run_to_end(&rig, &job);

    assert!(!project.join("memory").exists());
    assert!(project.join("old.jsonl").exists());
}

#[test]
fn a_memory_folder_that_was_there_before_stays() {
    let rig = Rig::new();
    let key = project_key(&rig.p("job").canonicalize().unwrap());
    let memory = rig.p("cfg/projects").join(&key).join("memory");
    fs::create_dir_all(&memory).unwrap();
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:ok");

    run_to_end(&rig, &job);

    assert!(memory.is_dir());
}

#[test]
fn a_memory_folder_with_notes_in_it_stays() {
    let rig = Rig::new();
    let key = project_key(&rig.p("job").canonicalize().unwrap());
    let memory = rig.p("cfg/projects").join(&key).join("memory");
    // The fake makes the folder as Claude Code does, then saves a note in it during the run.
    let job = rig.job(Endpoint::Console, "p1/claude-haiku-5-5", "MODE:note");

    run_to_end(&rig, &job);

    assert!(memory.join("note.md").exists());
}

#[test]
fn claude_is_found_by_claude_bin_then_by_the_absolute_path() {
    let t = tempfile::tempdir().unwrap();
    let bin_a = t.path().join("a");
    let bin_b = t.path().join("b");
    fs::create_dir_all(&bin_a).unwrap();
    fs::create_dir_all(&bin_b).unwrap();
    let exe_a = bin_a.join("claude");
    let exe_b = bin_b.join("claude");
    for exe in [&exe_a, &exe_b] {
        fs::write(exe, "#!/bin/sh\n").unwrap();
        fs::set_permissions(exe, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("relative/dir:{}", bin_b.display());

    // CLAUDE_BIN wins when it is absolute and executable.
    let env = Env::default()
        .with("CLAUDE_BIN", exe_a.to_str().unwrap())
        .with("PATH", &path);
    assert_eq!(find_claude(&env), Some(exe_a.clone()));

    // A relative CLAUDE_BIN is refused: the lookup falls back to the path.
    let env = Env::default()
        .with("CLAUDE_BIN", "bin/claude")
        .with("PATH", &path);
    assert_eq!(find_claude(&env), Some(exe_b.clone()));

    // So is one that cannot run.
    let plain = bin_a.join("plain");
    fs::write(&plain, "x").unwrap();
    let env = Env::default()
        .with("CLAUDE_BIN", plain.to_str().unwrap())
        .with("PATH", &path);
    assert_eq!(find_claude(&env), Some(exe_b));

    // Nothing found: None.
    assert_eq!(
        find_claude(&Env::default().with("PATH", "relative/dir")),
        None
    );
}

#[test]
fn an_empty_allow_list_leaves_out_the_flag() {
    let rig = Rig::new();
    let mut job = rig.job(Endpoint::Go, "glm-5.3-flash", "MODE:ok");
    job.filter.allowed_tools.clear();
    let list = argv(&job, Path::new("/run/settings.json"));
    let text: Vec<String> = list
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    assert_eq!(value_after(&text, "--settings"), "/run/settings.json");
    assert!(!text.iter().any(|a| a == "--allowedTools"));
}
