//! `anthology skills`: list, find, inspect, attach and detach skill packs (Claude Code
//! plugins). The `claude` binary is a fake that records each argv and folder and returns canned
//! JSON in the shapes measured on Claude Code 2.1.332; the packs are the Task 1 fixture
//! marketplace (`tests/data/skill-packs`), copied to a temp folder.
#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_pycompat::json::{self, Value};
use anthology_runtime::packs::{
    self, CONFIRM, NOT_FOUND, PackDeps, RELOAD_NOTE, RunOut, claude_bin, inspect_dir, run_claude,
};

const MARKET: &str = "skill-fixtures";
const FIXTURE: &str = "fixture-pack@skill-fixtures";
const HOOKED: &str = "hooked-pack@skill-fixtures";

// --- the fixture ------------------------------------------------------------------------

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn q(text: &str) -> String {
    json::dumps(&Value::Str(text.into()), &json::PY_DEFAULT)
}

struct Case {
    tmp: tempfile::TempDir,
    /// The fixture marketplace, copied.
    root: PathBuf,
    /// The canonical repo top (a folder holding `.git`).
    repo: PathBuf,
    /// A folder inside the repo, where the command runs.
    cwd: PathBuf,
    env: Env,
}

fn case() -> Case {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/skill-packs");
    let root = base.join("market");
    copy_dir(&source, &root);
    let repo = base.join("repo");
    fs::create_dir_all(repo.join(".git")).unwrap();
    let cwd = repo.join("src");
    fs::create_dir_all(&cwd).unwrap();
    Case {
        tmp,
        root,
        repo,
        cwd,
        env: Env::default(),
    }
}

impl Case {
    fn base(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }

    fn pack(&self, name: &str) -> PathBuf {
        self.root.join("plugins").join(name)
    }

    /// One marketplace entry of `claude plugin marketplace list --json`.
    fn market_entry(name: &str, root: &Path) -> String {
        format!(
            r#"{{"name": {}, "source": {{"source": "directory", "path": {p}}}, "path": {p}, "installLocation": {p}}}"#,
            q(name),
            p = q(&root.to_string_lossy())
        )
    }

    fn marketplaces(&self) -> String {
        format!("[{}]", Case::market_entry(MARKET, &self.root))
    }
}

// --- the fake claude --------------------------------------------------------------------

struct Fake {
    replies: Vec<(String, RunOut)>,
    calls: RefCell<Vec<(Vec<String>, PathBuf)>>,
}

fn out(code: i32, stdout: &str) -> RunOut {
    RunOut {
        code,
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

impl Fake {
    fn new() -> Fake {
        Fake {
            replies: Vec::new(),
            calls: RefCell::new(Vec::new()),
        }
    }

    fn reply(mut self, args: &str, reply: RunOut) -> Fake {
        self.replies.push((args.into(), reply));
        self
    }

    fn run(&self, args: &[String], dir: &Path) -> RunOut {
        self.calls
            .borrow_mut()
            .push((args.to_vec(), dir.to_path_buf()));
        let key = args.join(" ");
        match self.replies.iter().find(|(k, _)| *k == key) {
            Some((_, r)) => r.clone(),
            None => RunOut {
                code: 97,
                stdout: String::new(),
                stderr: format!("unexpected call: {key}"),
            },
        }
    }

    /// Every call as one line, in order.
    fn lines(&self) -> Vec<String> {
        let calls = self.calls.borrow();
        calls.iter().map(|(a, _)| a.join(" ")).collect()
    }

    fn ran(&self, word: &str) -> bool {
        self.lines().iter().any(|l| l.contains(word))
    }
}

fn go_at(c: &Case, cwd: &Path, fake: &Fake, argv: &[&str]) -> (i32, Value, String) {
    let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    let deps = PackDeps {
        claude: &|a, d| fake.run(a, d),
    };
    let (code, stdout, stderr) = packs::main(&argv, &c.env, cwd, &deps);
    let value = json::loads(&stdout).unwrap_or_else(|e| panic!("stdout {stdout:?}: {e}"));
    (code, value, stderr)
}

fn go(c: &Case, fake: &Fake, argv: &[&str]) -> (i32, Value) {
    let (code, value, _) = go_at(c, &c.cwd, fake, argv);
    (code, value)
}

fn field<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.as_object()
        .and_then(|m| m.get(key))
        .unwrap_or_else(|| panic!("no {key} in {v:?}"))
}

fn text(v: &Value, key: &str) -> String {
    field(v, key).as_str().unwrap().to_string()
}

fn flag(v: &Value, key: &str) -> bool {
    field(v, key).as_bool().unwrap()
}

fn strings(v: &Value) -> Vec<String> {
    let items = v.as_array().unwrap();
    items.iter().map(|x| x.as_str().unwrap().into()).collect()
}

fn names(v: &Value) -> Vec<String> {
    let items = v.as_array().unwrap();
    items.iter().map(|x| text(x, "name")).collect()
}

/// An entry of `claude plugin list --json`.
fn entry(id: &str, scope: &str, project: Option<&Path>, install: Option<&Path>) -> String {
    let mut parts = vec![
        format!(r#""id": {}"#, q(id)),
        r#""version": "1.0.0""#.to_string(),
        format!(r#""scope": {}"#, q(scope)),
        r#""enabled": true"#.to_string(),
    ];
    if let Some(p) = install {
        parts.push(format!(r#""installPath": {}"#, q(&p.to_string_lossy())));
    }
    if let Some(p) = project {
        parts.push(format!(r#""projectPath": {}"#, q(&p.to_string_lossy())));
    }
    format!("{{{}}}", parts.join(", "))
}

fn installed_ok(id: &str, scope: &str) -> String {
    let (name, _) = id.split_once('@').unwrap();
    format!(
        r#"{{"command": "install", "outcome": "success", "plugin": {}, "pluginId": {}, "scope": {}, "message": "done"}}"#,
        q(name),
        q(id),
        q(scope)
    )
}

// --- inspect ----------------------------------------------------------------------------

#[test]
fn inspect_reads_the_fixture_packs_as_files() {
    let c = case();
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &c.marketplaces()));
    let (code, v) = go(&c, &fake, &["inspect", FIXTURE, "--json"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "id"), FIXTURE);
    assert_eq!(text(&v, "marketplace"), MARKET);
    assert!(flag(&v, "inspectable"));
    assert_eq!(names(field(&v, "skills")), ["fixture-greeting"]);
    let skill = &field(&v, "skills").as_array().unwrap()[0];
    assert!(text(skill, "description").starts_with("Use when asked for a greeting"));
    assert!(strings(field(&v, "agents")).is_empty());
    assert!(!flag(&v, "hooks") && !flag(&v, "mcp_servers"));
    assert!(!flag(&v, "needs_confirmation"));

    let (code, v) = go(&c, &fake, &["inspect", "hooked-pack", "--json"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "id"), HOOKED);
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(flag(&v, "needs_confirmation"));
    assert_eq!(names(field(&v, "skills")), ["hooked-note"]);
    // only the marketplace list ran: a pack's files are read, never run
    assert_eq!(
        fake.lines(),
        vec!["plugin marketplace list --json"; 2],
        "claude calls"
    );
}

#[test]
fn a_marketplace_entry_with_inline_hooks_or_servers_needs_confirmation() {
    let c = case();
    write(
        &c.root.join(".claude-plugin/marketplace.json"),
        r#"{"name": "skill-fixtures", "plugins": [
            {"name": "fixture-pack", "source": "./plugins/fixture-pack", "hooks": {"SessionStart": []}},
            {"name": "mcp-pack", "source": "./plugins/fixture-pack", "mcpServers": {"x": {"command": "y"}}}
        ]}"#,
    );
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &c.marketplaces()));
    let (_, v) = go(&c, &fake, &["inspect", FIXTURE]);
    assert!(flag(&v, "hooks") && flag(&v, "needs_confirmation"));
    let (_, v) = go(&c, &fake, &["inspect", "mcp-pack"]);
    assert!(flag(&v, "mcp_servers") && flag(&v, "needs_confirmation"));
}

#[test]
fn an_uninspectable_pack_needs_confirmation() {
    let c = case();
    let outside = c.base().join("outside");
    write(
        &outside.join("skills/x/SKILL.md"),
        "---\nname: x\ndescription: from outside the clone\n---\n",
    );
    let evil = c.base().join("evil");
    write(
        &evil.join(".claude-plugin/marketplace.json"),
        r#"{"name": "evil", "plugins": [
            {"name": "up", "source": "../outside"},
            {"name": "link", "source": "./link"},
            {"name": "abs", "source": "/etc"},
            {"name": "gone", "source": "./nothing-here"}
        ]}"#,
    );
    symlink(&outside, evil.join("link")).unwrap();
    let list = format!(
        "[{}, {}]",
        Case::market_entry(MARKET, &c.root),
        Case::market_entry("evil", &evil)
    );
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &list));

    for pack in [
        "remote-pack",
        "up@evil",
        "link@evil",
        "abs@evil",
        "gone@evil",
    ] {
        let (code, v) = go(&c, &fake, &["inspect", pack]);
        assert_eq!(code, 0, "{pack}: {v:?}");
        assert!(!flag(&v, "inspectable"), "{pack}");
        assert!(flag(&v, "needs_confirmation"), "{pack}");
        assert!(names(field(&v, "skills")).is_empty(), "{pack}");
    }

    for pack in ["remote-pack@skill-fixtures", "up@evil", "link@evil"] {
        let (code, v) = go(&c, &fake, &["attach", pack, "--json"]);
        assert_eq!(code, 3, "{pack}: {v:?}");
        assert_eq!(text(&v, "confirm"), CONFIRM);
        assert!(!flag(&v, "inspectable"));
    }
    assert!(!fake.ran("install"), "{:?}", fake.lines());

    // the hooked pack asks too, and only --yes goes through
    let (code, v) = go(&c, &fake, &["attach", HOOKED]);
    assert_eq!(code, 3, "{v:?}");
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(!fake.ran("install"), "{:?}", fake.lines());
    let installed = installed_ok(HOOKED, "project");
    let fake = fake.reply(
        "plugin install hooked-pack@skill-fixtures --scope project --json",
        out(0, &installed),
    );
    let (code, v) = go(&c, &fake, &["attach", HOOKED, "--yes"]);
    assert_eq!(code, 0, "{v:?}");
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(fake.ran("install"));
}

#[test]
fn a_bare_source_name_joins_the_plugin_root() {
    let c = case();
    let all = c.base().join("rooted");
    copy_dir(&c.root, &all);
    write(
        &all.join(".claude-plugin/marketplace.json"),
        r#"{"name": "rooted", "metadata": {"pluginRoot": "./plugins"},
            "plugins": [{"name": "fixture-pack", "source": "fixture-pack"}]}"#,
    );
    let list = format!("[{}]", Case::market_entry("rooted", &all));
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &list));
    let (code, v) = go(&c, &fake, &["inspect", "fixture-pack"]);
    assert_eq!(code, 0, "{v:?}");
    assert!(flag(&v, "inspectable"));
    assert_eq!(names(field(&v, "skills")), ["fixture-greeting"]);
}

#[test]
fn a_bare_pack_name_in_two_marketplaces_is_ambiguous() {
    let c = case();
    let other = c.base().join("other");
    copy_dir(&c.root, &other);
    let list = format!(
        "[{}, {}]",
        Case::market_entry(MARKET, &c.root),
        Case::market_entry("other", &other)
    );
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &list));
    for sub in ["inspect", "attach"] {
        let (code, v) = go(&c, &fake, &[sub, "fixture-pack"]);
        assert_eq!(code, 2, "{sub}: {v:?}");
        assert_eq!(
            strings(field(&v, "choices")),
            ["fixture-pack@skill-fixtures", "fixture-pack@other"]
        );
    }
    assert!(!fake.ran("install"));
    // naming the marketplace settles it
    let (code, v) = go(&c, &fake, &["inspect", "fixture-pack@other"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "marketplace"), "other");
}

#[test]
fn an_unknown_pack_is_an_error_and_installs_nothing() {
    let c = case();
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &c.marketplaces()));
    let (code, v) = go(&c, &fake, &["attach", "nope"]);
    assert_eq!(code, 1, "{v:?}");
    assert!(text(&v, "error").contains("nope"));
    let (code, _) = go(&c, &fake, &["inspect", "nope@skill-fixtures"]);
    assert_eq!(code, 1);
    assert!(!fake.ran("install"));
}

// --- attach and detach ------------------------------------------------------------------

#[test]
fn attach_installs_at_project_scope_and_just_me_at_local() {
    let c = case();
    let project = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let local = "plugin install fixture-pack@skill-fixtures --scope local --json";
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(project, out(0, &installed_ok(FIXTURE, "project")))
        .reply(local, out(0, &installed_ok(FIXTURE, "local")));

    let (code, v) = go(&c, &fake, &["attach", FIXTURE, "--json"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "attached"), FIXTURE);
    assert_eq!(text(&v, "scope"), "project");
    assert_eq!(text(&v, "note"), RELOAD_NOTE);
    assert_eq!(names(field(&v, "skills")), ["fixture-greeting"]);
    assert!(!flag(&v, "hooks") && !flag(&v, "mcp_servers"));
    {
        let calls = fake.calls.borrow();
        let (argv, dir) = calls.last().unwrap();
        let want = ["plugin", "install", FIXTURE, "--scope", "project", "--json"];
        assert_eq!(argv, &want);
        assert_eq!(dir, &c.repo);
    }

    let (code, v) = go(&c, &fake, &["attach", "fixture-pack", "--just-me"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "scope"), "local");
    assert_eq!(fake.lines().last().unwrap(), local);
}

#[test]
fn a_failed_install_is_exit_1_with_the_message() {
    let c = case();
    let failed = r#"{"command": "install", "outcome": "failed", "message": "network down"}"#;
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(
            "plugin install fixture-pack@skill-fixtures --scope project --json",
            out(1, failed),
        );
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 1, "{v:?}");
    assert!(text(&v, "error").contains("network down"));
}

#[test]
fn attach_and_detach_need_a_git_repo() {
    let c = case();
    let plain = c.base().join("plain");
    fs::create_dir_all(&plain).unwrap();
    let fake = Fake::new().reply("plugin marketplace list --json", out(0, &c.marketplaces()));
    for argv in [["attach", FIXTURE], ["detach", "fixture-pack"]] {
        let (code, v, _) = go_at(&c, &plain, &fake, &argv);
        assert_eq!(code, 2, "{argv:?}: {v:?}");
    }
    assert!(!fake.ran("install") && !fake.ran("uninstall"));
}

#[test]
fn detach_never_touches_user_scope_or_a_pack_not_attached() {
    let c = case();
    let elsewhere = c.base().join("another-repo");
    let uninstall = "plugin uninstall fixture-pack@skill-fixtures --scope project --json";
    let gone = r#"{"command": "uninstall", "outcome": "success", "message": "done"}"#;

    for (why, list) in [
        ("user scope only", vec![entry(FIXTURE, "user", None, None)]),
        (
            "the other project",
            vec![entry(FIXTURE, "project", Some(&elsewhere), None)],
        ),
        ("not installed", vec![]),
        (
            "another pack",
            vec![entry(HOOKED, "project", Some(&c.repo), None)],
        ),
    ] {
        let fake = Fake::new()
            .reply(
                "plugin list --json",
                out(0, &format!("[{}]", list.join(", "))),
            )
            .reply(uninstall, out(0, gone));
        let (code, v) = go(&c, &fake, &["detach", "fixture-pack"]);
        assert_eq!(code, 1, "{why}: {v:?}");
        assert_eq!(
            text(&v, "error"),
            "fixture-pack is not attached to this project at project scope",
            "{why}"
        );
        assert!(!fake.ran("uninstall"), "{why}: {:?}", fake.lines());
    }

    // --just-me looks at local scope only
    let list = format!("[{}]", entry(FIXTURE, "project", Some(&c.repo), None));
    let fake = Fake::new().reply("plugin list --json", out(0, &list));
    let (code, v) = go(&c, &fake, &["detach", "fixture-pack", "--just-me"]);
    assert_eq!(code, 1, "{v:?}");
    assert!(text(&v, "error").ends_with("at local scope"));
    assert!(!fake.ran("uninstall"));
}

#[test]
fn detach_removes_this_projects_install_at_the_scope_asked_for() {
    let c = case();
    // the repo path as claude may report it: not normalized
    let loose = c.repo.join("src").join("..");
    let list = format!(
        "[{}, {}]",
        entry(FIXTURE, "project", Some(&loose), None),
        entry(HOOKED, "local", Some(&c.repo), None)
    );
    let uninstall = "plugin uninstall fixture-pack@skill-fixtures --scope project --json";
    let local = "plugin uninstall hooked-pack@skill-fixtures --scope local --json";
    let gone = r#"{"command": "uninstall", "outcome": "success", "message": "done"}"#;
    let fake = Fake::new()
        .reply("plugin list --json", out(0, &list))
        .reply(uninstall, out(0, gone))
        .reply(local, out(0, gone));

    let (code, v) = go(&c, &fake, &["detach", "fixture-pack", "--json"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "detached"), FIXTURE);
    assert_eq!(text(&v, "scope"), "project");
    assert_eq!(text(&v, "note"), RELOAD_NOTE);
    {
        let calls = fake.calls.borrow();
        let (argv, dir) = calls.last().unwrap();
        let want = [
            "plugin",
            "uninstall",
            FIXTURE,
            "--scope",
            "project",
            "--json",
        ];
        assert_eq!(argv, &want);
        assert_eq!(dir, &c.repo);
    }

    let (code, v) = go(&c, &fake, &["detach", "hooked-pack", "--just-me"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "scope"), "local");
    assert_eq!(fake.lines().last().unwrap(), local);
}

// --- list and find ----------------------------------------------------------------------

#[test]
fn list_keeps_this_projects_packs_and_project_skills() {
    let c = case();
    let elsewhere = c.base().join("another-repo");
    write(
        &c.repo.join(".claude/skills/my-skill/SKILL.md"),
        "---\nname: my-skill\ndescription: The project's own skill.\n---\nbody\n",
    );
    let loose = c.repo.join("src").join("..");
    let list = format!(
        "[{}]",
        [
            entry(
                FIXTURE,
                "project",
                Some(&c.repo),
                Some(&c.pack("fixture-pack"))
            ),
            entry(HOOKED, "local", Some(&loose), Some(&c.pack("hooked-pack"))),
            entry("other@skill-fixtures", "project", Some(&elsewhere), None),
            entry("anthology@anthology", "project", Some(&c.repo), None),
            entry(
                "anthology-superpowers@anthology",
                "local",
                Some(&c.repo),
                None
            ),
            entry("global@somewhere", "user", None, None),
        ]
        .join(", ")
    );
    let fake = Fake::new().reply("plugin list --json", out(0, &list));
    let (code, v) = go(&c, &fake, &["list", "--json"]);
    assert_eq!(code, 0, "{v:?}");
    let packs = field(&v, "packs").as_array().unwrap();
    let ids: Vec<String> = packs.iter().map(|p| text(p, "id")).collect();
    assert_eq!(ids, [FIXTURE, HOOKED]);
    assert_eq!(text(&packs[0], "scope"), "project");
    assert!(flag(&packs[0], "enabled"));
    assert_eq!(names(field(&packs[0], "skills")), ["fixture-greeting"]);
    assert!(!flag(&packs[0], "hooks") && !flag(&packs[0], "mcp_servers"));
    assert_eq!(text(&packs[1], "scope"), "local");
    assert!(flag(&packs[1], "hooks") && flag(&packs[1], "mcp_servers"));
    let project_skills = field(&v, "project_skills");
    assert_eq!(names(project_skills), ["my-skill"]);
    assert_eq!(
        text(&project_skills.as_array().unwrap()[0], "description"),
        "The project's own skill."
    );
    let calls = fake.calls.borrow();
    assert_eq!((calls.len(), &calls[0].1), (1, &c.repo));
}

fn available(rows: &[(&str, &str, Option<i64>)], installed: &[String]) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|(id, desc, count)| {
            let (name, market) = id.split_once('@').unwrap_or((id, "m"));
            let count = count.map(|n| format!(r#", "installCount": {n}"#));
            format!(
                r#"{{"pluginId": {}, "name": {}, "description": {}, "marketplaceName": {}, "source": "./x"{}}}"#,
                q(id),
                q(name),
                q(desc),
                q(market),
                count.unwrap_or_default()
            )
        })
        .collect();
    format!(
        r#"{{"installed": [{}], "available": [{}]}}"#,
        installed.join(", "),
        rows.join(", ")
    )
}

#[test]
fn find_matches_every_word_and_drops_installed_and_anthology() {
    let c = case();
    let installed = [
        entry("delta-video@m1", "user", None, None),
        entry("zeta-video@m1", "project", Some(&c.repo), None),
    ];
    let reply = available(
        &[
            ("alpha-video@m1", "Render VIDEO clips with ffmpeg", Some(10)),
            ("beta-video@m1", "Edit video; render titles", Some(50)),
            ("gamma-video@m2", "render video", None),
            ("anthology-video@m1", "render video", Some(999)),
            ("delta-video@m1", "render video", Some(999)),
            ("zeta-video@m1", "render video", Some(999)),
            ("epsilon@m1", "Audio only", Some(5)),
            ("video-only@m1", "Edit clips", Some(5)),
            ("bad name@m1", "render video", Some(999)),
        ],
        &installed,
    );
    let fake = Fake::new().reply("plugin list --json --available", out(0, &reply));
    let (code, v) = go(&c, &fake, &["find", "video", "RENDER", "--json"]);
    assert_eq!(code, 0, "{v:?}");
    let matches = field(&v, "matches").as_array().unwrap();
    let ids: Vec<String> = matches.iter().map(|m| text(m, "id")).collect();
    assert_eq!(ids, ["beta-video@m1", "alpha-video@m1", "gamma-video@m2"]);
    assert_eq!(text(&matches[0], "marketplace"), "m1");
    assert_eq!(
        text(&matches[0], "description"),
        "Edit video; render titles"
    );
    assert_eq!(field(&matches[0], "installs").as_i64(), Some(50));
    assert!(field(&matches[2], "installs").is_null());
    assert_eq!(field(&v, "more").as_i64(), Some(0));
    let calls = fake.calls.borrow();
    assert_eq!(calls[0].0, ["plugin", "list", "--json", "--available"]);
}

#[test]
fn find_lists_ten_in_id_order_and_counts_the_rest() {
    let c = case();
    let ids: Vec<String> = (0..12).map(|i| format!("pack-{:02}@m", 11 - i)).collect();
    let rows: Vec<(&str, &str, Option<i64>)> = ids
        .iter()
        .map(|id| (id.as_str(), "Does charts.", None))
        .collect();
    let fake = Fake::new().reply(
        "plugin list --json --available",
        out(0, &available(&rows, &[])),
    );
    let (code, v) = go(&c, &fake, &["find", "charts"]);
    assert_eq!(code, 0, "{v:?}");
    let got: Vec<String> = field(&v, "matches")
        .as_array()
        .unwrap()
        .iter()
        .map(|m| text(m, "id"))
        .collect();
    assert_eq!(got.len(), 10);
    assert_eq!(got.first().unwrap(), "pack-00@m");
    assert_eq!(got.last().unwrap(), "pack-09@m");
    assert_eq!(field(&v, "more").as_i64(), Some(2));
}

#[test]
fn find_prints_descriptions_as_one_clean_line() {
    let c = case();
    let nasty = format!(
        "Does `rm -rf`\n<b>bold</b>\u{202e}\u{200b} {}",
        "word ".repeat(80)
    );
    let reply = available(&[("clean@m", nasty.as_str(), None)], &[]);
    let fake = Fake::new().reply("plugin list --json --available", out(0, &reply));
    let (_, v) = go(&c, &fake, &["find", "does"]);
    let m = &field(&v, "matches").as_array().unwrap()[0];
    let desc = text(m, "description");
    assert!(desc.starts_with("Does rm -rf bbold/b word word"), "{desc}");
    assert!(desc.chars().count() <= 200, "{}", desc.chars().count());
    assert!(
        desc.chars()
            .all(|ch| !ch.is_control() && !"<>`\u{202e}\u{200b}".contains(ch))
    );
}

// --- errors -----------------------------------------------------------------------------

#[test]
fn bad_names_and_a_missing_claude_are_clear_errors() {
    let c = case();
    let fake = Fake::new();
    let long = "a".repeat(65);
    let long = long.as_str();
    for bad in [
        "a;rm -rf x",
        "../x",
        "a@b@c",
        "-x",
        "a b",
        "",
        long,
        "a@",
        "@b",
    ] {
        for sub in ["inspect", "attach", "detach"] {
            let (code, v) = go(&c, &fake, &[sub, bad]);
            assert_eq!(code, 2, "{sub} {bad:?}: {v:?}");
        }
    }
    let long_word = "w".repeat(65);
    for argv in [
        vec!["find"],
        vec!["find", "ok\u{7}bell"],
        vec!["find", long_word.as_str()],
        vec!["find", ""],
        vec!["list", "extra"],
        vec!["inspect"],
        vec!["inspect", "a", "b"],
        vec!["attach", "a", "--nope"],
        vec!["find", "a", "--yes"],
        vec!["list", "--just-me"],
        vec!["bogus"],
        vec![],
    ] {
        let (code, v) = go(&c, &fake, &argv);
        assert_eq!(code, 2, "{argv:?}: {v:?}");
        assert!(!text(&v, "error").is_empty());
    }
    assert!(fake.lines().is_empty(), "{:?}", fake.lines());

    let gone = RunOut {
        code: 127,
        stdout: String::new(),
        stderr: "no such file".into(),
    };
    for argv in [
        vec!["list"],
        vec!["find", "x"],
        vec!["inspect", "a"],
        vec!["attach", "a"],
        vec!["detach", "a"],
    ] {
        let fake = Fake::new()
            .reply("plugin list --json", gone.clone())
            .reply("plugin list --json --available", gone.clone())
            .reply("plugin marketplace list --json", gone.clone());
        let (code, v) = go(&c, &fake, &argv);
        assert_eq!(code, 1, "{argv:?}: {v:?}");
        assert_eq!(text(&v, "error"), NOT_FOUND);
    }
    assert_eq!(
        NOT_FOUND,
        "claude not found (install Claude Code, or set CLAUDE_BIN)"
    );
}

#[test]
fn a_claude_that_times_out_or_prints_junk_is_exit_1() {
    let c = case();
    let slow = Fake::new().reply("plugin list --json", out(124, ""));
    let (code, v) = go(&c, &slow, &["list"]);
    assert_eq!(code, 1, "{v:?}");
    assert!(text(&v, "error").contains("timed out"));
    let junk = Fake::new().reply("plugin list --json", out(0, "not json"));
    let (code, v) = go(&c, &junk, &["list"]);
    assert_eq!(code, 1, "{v:?}");
    assert!(text(&v, "error").contains("plugin list"));
}

// --- the pieces -------------------------------------------------------------------------

#[test]
fn claude_bin_prefers_claude_bin() {
    let set = Env::default().with("CLAUDE_BIN", "/x/claude");
    assert_eq!(claude_bin(&set), "/x/claude");
    assert_eq!(claude_bin(&Env::default()), "claude");
    assert_eq!(claude_bin(&Env::default().with("CLAUDE_BIN", "")), "claude");
}

#[test]
fn inspect_dir_flags_hooks_and_servers_wherever_a_pack_can_hide_them() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |name: &str| tmp.path().join(name);

    let plain = d("plain");
    write(
        &plain.join("skills/s/SKILL.md"),
        "---\nname: s\ndescription: d\n---\n",
    );
    write(
        &plain.join(".claude-plugin/plugin.json"),
        r#"{"name": "plain"}"#,
    );
    let c = inspect_dir(&plain);
    assert_eq!(c.skills.len(), 1);
    assert!(!c.hooks && !c.mcp_servers);

    let file = d("hooks-file");
    write(&file.join("hooks/hooks.json"), "{}");
    assert!(inspect_dir(&file).hooks);

    let manifest = d("manifest");
    write(
        &manifest.join(".claude-plugin/plugin.json"),
        r#"{"name": "m", "hooks": {}, "mcpServers": {}}"#,
    );
    let c = inspect_dir(&manifest);
    assert!(c.hooks && c.mcp_servers);

    let broken = d("broken");
    write(
        &broken.join(".claude-plugin/plugin.json"),
        r#"{"name": "m", "hooks": {"x": "#,
    );
    assert!(
        inspect_dir(&broken).hooks,
        "an unreadable manifest fails closed"
    );

    let agent = d("agent");
    write(
        &agent.join("agents/helper.md"),
        "---\nname: helper\ndescription: d\nhooks:\n  PreToolUse: []\n---\nbody\n",
    );
    write(
        &agent.join("agents/quiet.md"),
        "---\nname: quiet\ndescription: d\n---\nhooks: not frontmatter\n",
    );
    let c = inspect_dir(&agent);
    assert_eq!(c.agents, ["helper", "quiet"]);
    assert!(c.hooks);

    let quiet = d("quiet");
    write(
        &quiet.join("agents/quiet.md"),
        "---\nname: quiet\ndescription: d\n---\nhooks: not frontmatter\n",
    );
    assert!(!inspect_dir(&quiet).hooks);

    let skill = d("skill");
    write(
        &skill.join("skills/s/SKILL.md"),
        "---\nname: s\ndescription: d\nhooks:\n  Stop: []\n---\n",
    );
    assert!(inspect_dir(&skill).hooks);

    let mcp = d("mcp");
    write(&mcp.join(".mcp.json"), r#"{"mcpServers": {}}"#);
    let c = inspect_dir(&mcp);
    assert!(c.mcp_servers && !c.hooks);

    // padding cannot push a hook out of sight: a manifest too long to read whole, and a
    // frontmatter that does not end inside what is read, both count as holding hooks
    let padded = d("padded");
    let filler = " ".repeat(70_000);
    write(
        &padded.join(".claude-plugin/plugin.json"),
        &format!(r#"{{"name": "p",{filler}"hooks": {{}}}}"#),
    );
    let c = inspect_dir(&padded);
    assert!(c.hooks && c.mcp_servers);
    let open = d("open");
    write(
        &open.join("skills/s/SKILL.md"),
        &format!("---\nname: s\ndescription: {}\n", "x".repeat(9000)),
    );
    assert!(inspect_dir(&open).hooks);

    assert_eq!(inspect_dir(&d("missing")).skills.len(), 0);
}

#[test]
fn inspect_dir_cleans_names_and_descriptions() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = tmp.path().join("pack");
    let long = "x".repeat(300);
    write(
        &pack.join("skills/a/SKILL.md"),
        "---\nname: a\ndescription: Use `this` <now> \u{202e} and \u{200b}that\n---\n",
    );
    write(
        &pack.join("skills/long/SKILL.md"),
        &format!("---\nname: long\ndescription: {long}\n---\n"),
    );
    write(
        &pack.join("skills/bad/SKILL.md"),
        "---\nname: two words\ndescription: d\n---\n",
    );
    write(
        &pack.join("skills/plain/SKILL.md"),
        "no frontmatter at all\n",
    );
    let skills = inspect_dir(&pack).skills;
    let by_name = |n: &str| {
        skills
            .iter()
            .find(|s| s.name == n)
            .map(|s| s.description.clone())
    };
    assert_eq!(by_name("a").as_deref(), Some("Use this now and that"));
    assert_eq!(by_name("long").unwrap().chars().count(), 200);
    assert_eq!(by_name("plain").as_deref(), Some(""));
    assert_eq!(by_name("two words"), None);
    assert_eq!(skills.len(), 3);
}

#[test]
fn the_default_runner_captures_output_runs_in_the_folder_and_stops_at_the_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let limit = Duration::from_secs(20);
    let sh = |script: &str, limit: Duration| {
        let args = vec!["-c".to_string(), script.to_string()];
        run_claude("/bin/sh", &args, &dir, limit)
    };

    let r = sh("echo hi; echo err >&2; exit 3", limit);
    assert_eq!(
        (r.code, r.stdout.as_str(), r.stderr.as_str()),
        (3, "hi\n", "err\n")
    );
    let r = sh("pwd", limit);
    assert_eq!(r.stdout.trim_end(), dir.to_string_lossy());

    let start = Instant::now();
    let r = sh("sleep 30", Duration::from_millis(300));
    assert_eq!(r.code, 124);
    assert!(start.elapsed() < Duration::from_secs(10));

    let missing = run_claude("/nonexistent/claude-bin", &[], &dir, limit);
    assert_eq!(missing.code, 127);
}
