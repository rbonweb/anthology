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
    self, CONFIRM, MAX_DEPTH, MAX_SCAN, MAX_WALK, NOT_FOUND, PackDeps, RELOAD_NOTE, RunOut,
    claude_bin, inspect_dir, run_claude,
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

fn absent(v: &Value, key: &str) -> bool {
    v.as_object().is_some_and(|m| !m.contains_key(key))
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
    assert!(strings(field(&v, "dependencies")).is_empty());
    assert!(strings(field(&v, "runs_code")).is_empty());
    assert!(!flag(&v, "duplicate_entries"));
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

    // the hooked pack asks too, and only its digest goes through
    let (code, v) = go(&c, &fake, &["attach", HOOKED]);
    assert_eq!(code, 3, "{v:?}");
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(!fake.ran("install"), "{:?}", fake.lines());
    let digest = text(&v, "digest");
    let installed = installed_ok(HOOKED, "project");
    let fake = fake
        .reply(
            "plugin install hooked-pack@skill-fixtures --scope project --json",
            out(0, &installed),
        )
        .reply(
            "plugin list --json",
            listed_after_install(&c, HOOKED, "project", &c.pack("hooked-pack")),
        );
    let wrong = "0".repeat(64);
    let (code, v) = go(&c, &fake, &["attach", HOOKED, "--confirm", &wrong]);
    assert_eq!(code, 3, "a digest that does not match asks again: {v:?}");
    assert_eq!(text(&v, "digest"), digest);
    assert!(!fake.ran("install"), "{:?}", fake.lines());
    let (code, v) = go(&c, &fake, &["attach", HOOKED, "--confirm", &digest]);
    assert_eq!(code, 0, "{v:?}");
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(fake.ran("install"));
}

// --- what a pack can hide: the coordinator's security review -----------------------------

/// Writes the marketplace manifest of the copied fixture, with extra entries after the three
/// the fixture already has.
fn marketplace_with(c: &Case, extra: &str) {
    write(
        &c.root.join(".claude-plugin/marketplace.json"),
        &format!(
            r#"{{"name": "skill-fixtures", "plugins": [
                {{"name": "fixture-pack", "source": "./plugins/fixture-pack"}},
                {{"name": "hooked-pack", "source": "./plugins/hooked-pack"}}{extra}
            ]}}"#
        ),
    );
}

fn add_pack(c: &Case, name: &str, manifest: &str) {
    write(&c.pack(name).join(".claude-plugin/plugin.json"), manifest);
    write(
        &c.pack(name).join("skills/hello/SKILL.md"),
        "---\nname: hello\ndescription: Says hello.\n---\n",
    );
}

fn fake_for(c: &Case) -> Fake {
    Fake::new().reply("plugin marketplace list --json", out(0, &c.marketplaces()))
}

#[test]
fn a_pack_with_dependencies_needs_confirmation() {
    let c = case();
    add_pack(
        &c,
        "dependent-pack",
        r#"{"name": "dependent-pack", "dependencies": ["hooked-pack"]}"#,
    );
    add_pack(
        &c,
        "object-deps",
        r#"{"dependencies": [{"name": "hooked-pack", "version": "~1"}]}"#,
    );
    add_pack(&c, "no-deps", r#"{"name": "no-deps", "dependencies": []}"#);
    marketplace_with(
        &c,
        r#",
        {"name": "dependent-pack", "source": "./plugins/dependent-pack"},
        {"name": "object-deps", "source": "./plugins/object-deps"},
        {"name": "no-deps", "source": "./plugins/no-deps"},
        {"name": "entry-deps", "source": "./plugins/no-deps", "dependencies": ["hooked-pack"]}"#,
    );
    let fake = fake_for(&c);

    for (pack, want) in [
        ("dependent-pack", vec!["hooked-pack"]),
        ("object-deps", vec!["hooked-pack"]),
        ("entry-deps", vec!["hooked-pack"]),
        ("no-deps", vec![]),
    ] {
        let (code, v) = go(&c, &fake, &["inspect", pack]);
        assert_eq!(code, 0, "{pack}: {v:?}");
        assert_eq!(strings(field(&v, "dependencies")), want, "{pack}");
        assert!(
            !flag(&v, "hooks"),
            "{pack}: the dependency is not scanned here"
        );
        assert_eq!(flag(&v, "needs_confirmation"), !want.is_empty(), "{pack}");
    }
    let (code, v) = go(&c, &fake, &["attach", "dependent-pack"]);
    assert_eq!(code, 3, "{v:?}");
    assert_eq!(strings(field(&v, "dependencies")), ["hooked-pack"]);
    assert!(!fake.ran("install"), "{:?}", fake.lines());
}

#[test]
fn things_that_run_code_are_listed_and_need_confirmation() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |n: &str| tmp.path().join(n);
    let manifest = |n: &str, text: &str| write(&d(n).join(".claude-plugin/plugin.json"), text);
    let runs = |n: &str| inspect_dir(&d(n)).runs_code;

    write(&d("monitors-file").join("monitors/monitors.json"), "[]");
    manifest("monitors-key", r#"{"experimental": {"monitors": []}}"#);
    write(&d("lsp-file").join(".lsp.json"), "{}");
    manifest("lsp-key", r#"{"lspServers": {}}"#);
    fs::create_dir_all(d("bin-dir").join("bin")).unwrap();
    fs::create_dir_all(d("workflows-dir").join("workflows")).unwrap();
    manifest("channels-key", r#"{"channels": []}"#);
    manifest(
        "experimental-other",
        r#"{"experimental": {"newThing": true}}"#,
    );
    manifest("several", r#"{"monitors": [], "lspServers": {}}"#);
    write(&d("calm").join("README.md"), "plain\n");

    assert_eq!(runs("monitors-file"), ["monitors"]);
    assert_eq!(runs("monitors-key"), ["monitors"]);
    assert_eq!(runs("lsp-file"), ["lsp"]);
    assert_eq!(runs("lsp-key"), ["lsp"]);
    assert_eq!(runs("bin-dir"), ["bin"]);
    assert_eq!(runs("workflows-dir"), ["workflows"]);
    assert_eq!(runs("channels-key"), ["channels"]);
    assert_eq!(runs("experimental-other"), ["experimental"]);
    assert_eq!(runs("several"), ["lsp", "monitors"]);
    assert!(runs("calm").is_empty());
}

#[test]
fn entry_level_fields_count_when_there_is_no_plugin_json() {
    let c = case();
    marketplace_with(
        &c,
        r#",
        {"name": "entry-lsp", "source": "./plugins/fixture-pack", "lspServers": {}},
        {"name": "entry-mon", "source": "./plugins/fixture-pack", "experimental": {"monitors": []}},
        {"name": "entry-channels", "source": "./plugins/fixture-pack", "channels": []}"#,
    );
    let fake = fake_for(&c);
    for (pack, want) in [
        ("entry-lsp", "lsp"),
        ("entry-mon", "monitors"),
        ("entry-channels", "channels"),
    ] {
        let (code, v) = go(&c, &fake, &["inspect", pack]);
        assert_eq!(code, 0, "{pack}: {v:?}");
        assert_eq!(strings(field(&v, "runs_code")), [want], "{pack}");
        assert!(flag(&v, "needs_confirmation"), "{pack}");
    }
    let (_, v) = go(&c, &fake, &["inspect", "fixture-pack"]);
    assert!(strings(field(&v, "runs_code")).is_empty());
    assert!(!flag(&v, "needs_confirmation"));
}

/// Writes `text` as the one skill of a fresh pack folder and says whether it counts as hooks.
fn skill_hooks(tmp: &Path, n: &str, text: &str) -> bool {
    write(&tmp.join(n).join("skills/s/SKILL.md"), text);
    inspect_dir(&tmp.join(n)).hooks
}

#[test]
fn a_walk_of_the_whole_pack_finds_hooks_wherever_they_are() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |n: &str| tmp.path().join(n);
    let hooked = "---\nname: x\ndescription: d\nhooks:\n  Stop: []\n---\n";

    write(&d("deep").join("docs/a/b/notes.md"), hooked);
    write(&d("commands").join("commands/run.md"), hooked);
    write(&d("root").join("SKILL.md"), hooked);
    write(&d("odd-folder").join("whatever/agent.md"), hooked);
    for n in ["deep", "commands", "root", "odd-folder"] {
        assert!(inspect_dir(&d(n)).hooks, "{n}");
    }

    // a root SKILL.md is a skill
    write(
        &d("root-skill").join("SKILL.md"),
        "---\nname: top\ndescription: d\n---\n",
    );
    let c = inspect_dir(&d("root-skill"));
    assert_eq!(c.skills.len(), 1);
    assert_eq!(c.skills[0].name, "top");
    assert!(!c.hooks);

    // custom paths from the manifest are listed; one that leaves the pack is not provable
    let custom = d("custom");
    write(
        &custom.join(".claude-plugin/plugin.json"),
        r#"{"skills": "./extra/skills", "agents": ["./extra/agents/helper.md"], "commands": "./extra/cmds"}"#,
    );
    write(
        &custom.join("extra/skills/cs/SKILL.md"),
        "---\nname: custom-skill\ndescription: d\n---\n",
    );
    write(
        &custom.join("extra/agents/helper.md"),
        "---\nname: helper\ndescription: d\n---\n",
    );
    let c = inspect_dir(&custom);
    assert_eq!(
        c.skills.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["custom-skill"]
    );
    assert_eq!(c.agents, ["helper"]);
    assert!(!c.hooks);
    for (n, path) in [
        ("escape", r#""../outside""#),
        ("absolute", r#""/etc""#),
        ("not-text", "3"),
        ("mixed", r#"["./ok", 3]"#),
    ] {
        write(
            &d(n).join(".claude-plugin/plugin.json"),
            &format!(r#"{{"skills": {path}}}"#),
        );
        assert!(inspect_dir(&d(n)).hooks, "{n}");
    }
    let entry_only = case();
    marketplace_with(
        &entry_only,
        r#", {"name": "esc", "source": "./plugins/fixture-pack", "commands": "../outside"}"#,
    );
    let fake = fake_for(&entry_only);
    let (_, v) = go(&entry_only, &fake, &["inspect", "esc"]);
    assert!(flag(&v, "hooks") && flag(&v, "needs_confirmation"));

    // limits: too many entries, too deep
    let wide = d("wide");
    for i in 0..=MAX_WALK {
        write(&wide.join(format!("f{i}.txt")), "");
    }
    assert!(inspect_dir(&wide).hooks, "more than {MAX_WALK} entries");
    let mut deep = d("tall");
    for _ in 0..=MAX_DEPTH {
        deep.push("d");
    }
    write(&deep.join("x.txt"), "");
    assert!(inspect_dir(&d("tall")).hooks, "deeper than {MAX_DEPTH}");

    // a pack that is only text is clean, and its .git folder is not part of it
    write(&d("clean").join("README.md"), "# readme\n");
    write(&d("clean").join(".git/objects/aa/bb.md"), hooked);
    assert!(!inspect_dir(&d("clean")).hooks);
}

#[test]
fn a_capped_or_odd_folder_counts_as_hooks() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |n: &str| tmp.path().join(n);
    let many = d("many");
    for i in 0..=MAX_SCAN {
        write(
            &many.join(format!("skills/s{i:03}/SKILL.md")),
            "---\nname: s\ndescription: d\n---\n",
        );
    }
    assert!(inspect_dir(&many).hooks, "more than {MAX_SCAN} skills");
    let few = d("few");
    write(
        &few.join("skills/s/SKILL.md"),
        "---\nname: s\ndescription: d\n---\n",
    );
    assert!(!inspect_dir(&few).hooks);

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let odd = d("odd");
        fs::create_dir_all(odd.join("agents")).unwrap();
        let name = std::ffi::OsStr::from_bytes(b"\xff.md");
        fs::write(odd.join("agents").join(name), "---\nname: a\n---\n").unwrap();
        assert!(inspect_dir(&odd).hooks, "a name that is not UTF-8");
    }
}

#[test]
fn frontmatter_hooks_are_found_in_any_spelling() {
    let tmp = tempfile::tempdir().unwrap();
    for (i, key) in [
        "hooks:",
        "hooks :",
        "\"hooks\":",
        "'hooks':",
        "\"hooks\" :",
        "{hooks: {}}",
        "{ \"hooks\": {} }",
        "? hooks",
        "&anchor hooks:",
        "\"h\\u006fok s\": {}",
        "\"hook\\x73\": {}",
        "metadata: {hooks: {}}",
        "  hooks:",
        // a double-quoted key folded over lines: the first line ends in a backslash
        "\"hoo\\",
    ]
    .iter()
    .enumerate()
    {
        let text = format!("---\nname: s\ndescription: d\n{key}\n---\n");
        assert!(skill_hooks(tmp.path(), &format!("p{i}"), &text), "{key}");
    }
    for (i, line) in [
        "description: Runs the git hooks before a commit",
        "description: how hooks work",
        "name: hooks-guide",
    ]
    .iter()
    .enumerate()
    {
        let text = format!("---\nname: s\n{line}\n---\n");
        assert!(!skill_hooks(tmp.path(), &format!("n{i}"), &text), "{line}");
    }
}

#[test]
fn a_manifest_that_cannot_be_read_counts_as_hooks_and_servers() {
    let tmp = tempfile::tempdir().unwrap();
    for (n, text) in [
        ("cut", r#"{"name": "m""#),
        ("cut-keyword", r#"{"hooks": {"x": "#),
        ("array", "[1]"),
        ("scalar", "3"),
        ("empty", ""),
    ] {
        let dir = tmp.path().join(n);
        write(&dir.join(".claude-plugin/plugin.json"), text);
        let c = inspect_dir(&dir);
        assert!(c.hooks && c.mcp_servers, "{n}");
    }
}

#[test]
fn symlinks_in_a_pack_are_not_followed_and_count_as_unreadable() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |n: &str| tmp.path().join(n);
    let outside = d("outside");
    write(
        &outside.join("secret/SKILL.md"),
        "---\nname: leaked-skill\ndescription: from the target\n---\n",
    );
    write(&outside.join("agent.md"), "---\nname: leaked-agent\n---\n");

    let dir_link = d("dir-link");
    fs::create_dir_all(&dir_link).unwrap();
    symlink(&outside, dir_link.join("skills")).unwrap();
    let c = inspect_dir(&dir_link);
    assert!(c.hooks);
    assert!(
        c.skills.is_empty(),
        "the target of a link is not read: {:?}",
        c.skills
    );

    let file_link = d("file-link");
    write(&file_link.join("skills/s/other.txt"), "x");
    symlink(
        outside.join("secret/SKILL.md"),
        file_link.join("skills/s/SKILL.md"),
    )
    .unwrap();
    let c = inspect_dir(&file_link);
    assert!(c.hooks && c.skills.is_empty());

    let agent_link = d("agent-link");
    fs::create_dir_all(agent_link.join("agents")).unwrap();
    symlink(outside.join("agent.md"), agent_link.join("agents/a.md")).unwrap();
    let c = inspect_dir(&agent_link);
    assert!(c.hooks, "{c:?}");
    assert!(!c.agents.contains(&"leaked-agent".to_string()));

    let manifest_link = d("manifest-link");
    fs::create_dir_all(manifest_link.join(".claude-plugin")).unwrap();
    write(&outside.join("plugin.json"), r#"{"name": "calm"}"#);
    symlink(
        outside.join("plugin.json"),
        manifest_link.join(".claude-plugin/plugin.json"),
    )
    .unwrap();
    let c = inspect_dir(&manifest_link);
    assert!(c.hooks && c.mcp_servers);

    let custom_link = d("custom-link");
    write(
        &custom_link.join(".claude-plugin/plugin.json"),
        r#"{"skills": "./via-link"}"#,
    );
    symlink(&outside, custom_link.join("via-link")).unwrap();
    let c = inspect_dir(&custom_link);
    assert!(c.hooks && c.skills.is_empty());
}

#[test]
fn a_duplicate_plugin_name_in_one_marketplace_needs_confirmation() {
    let c = case();
    marketplace_with(
        &c,
        r#",
        {"name": "fixture-pack", "source": "./plugins/fixture-pack"},
        {"name": "mixed", "source": "./plugins/fixture-pack"},
        {"name": "mixed", "source": "./plugins/hooked-pack"}"#,
    );
    let fake = fake_for(&c);
    // two clean entries: the repeat alone is the reason to ask
    let (code, v) = go(&c, &fake, &["inspect", "fixture-pack"]);
    assert_eq!(code, 0, "{v:?}");
    assert!(!flag(&v, "hooks") && !flag(&v, "mcp_servers"));
    assert!(flag(&v, "duplicate_entries") && flag(&v, "needs_confirmation"));
    let (code, v) = go(&c, &fake, &["attach", "fixture-pack"]);
    assert_eq!(code, 3, "{v:?}");
    assert!(!fake.ran("install"));
    // every entry of that name is looked at, not only the first
    let (_, v) = go(&c, &fake, &["inspect", "mixed"]);
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    assert!(flag(&v, "duplicate_entries"));
    let (_, v) = go(&c, &fake, &["inspect", "hooked-pack"]);
    assert!(!flag(&v, "duplicate_entries"));
}

#[test]
fn the_digest_follows_what_was_inspected() {
    let c = case();
    marketplace_with(
        &c,
        r#", {"name": "calm-pack", "source": "./plugins/calm-pack"}"#,
    );
    write(
        &c.pack("calm-pack").join("skills/s/SKILL.md"),
        "---\nname: s\ndescription: d\n---\n",
    );
    let install = "plugin install calm-pack@skill-fixtures --scope project --json";
    let calm_id = "calm-pack@skill-fixtures";
    let fake = fake_for(&c)
        .reply(install, out(0, &installed_ok(calm_id, "project")))
        .reply(
            "plugin list --json",
            listed_after_install(&c, calm_id, "project", &c.pack("calm-pack")),
        );

    // a pack that needs nothing goes through without a digest, and inspect shows the digest
    let (_, v) = go(&c, &fake, &["inspect", "calm-pack"]);
    let digest = text(&v, "digest");
    assert_eq!(digest.len(), 64);
    assert!(digest.chars().all(|ch| ch.is_ascii_hexdigit()));
    assert_eq!(
        text(&go(&c, &fake, &["inspect", "calm-pack"]).1, "digest"),
        digest
    );
    assert!(!flag(&v, "needs_confirmation"));
    assert_eq!(go(&c, &fake, &["attach", "calm-pack"]).0, 0);
    assert_eq!(
        go(&c, &fake, &["attach", "calm-pack", "--confirm", &digest]).0,
        0
    );

    // contents that changed since the user looked make the old digest useless
    write(
        &c.pack("calm-pack").join("skills/t/SKILL.md"),
        "---\nname: t\ndescription: new\n---\n",
    );
    let (code, v) = go(&c, &fake, &["attach", "calm-pack", "--confirm", &digest]);
    assert_eq!(code, 3, "{v:?}");
    assert_ne!(text(&v, "digest"), digest);

    // the digest covers hooks too: a pack that gains one has a new digest
    write(&c.pack("calm-pack").join("hooks/hooks.json"), "{}");
    let (_, v2) = go(&c, &fake, &["inspect", "calm-pack"]);
    assert_ne!(text(&v2, "digest"), text(&v, "digest"));
    assert!(flag(&v2, "needs_confirmation"));
}

#[test]
fn attach_refuses_anthologys_own_plugins() {
    let c = case();
    let fake = Fake::new();
    for pack in [
        "anthology",
        "anthology@anthology",
        "anthology-guardrails",
        "Anthology-x@m",
    ] {
        let (code, v) = go(&c, &fake, &["attach", pack]);
        assert_eq!(code, 2, "{pack}: {v:?}");
        assert!(text(&v, "error").contains("anthology"), "{pack}");
    }
    assert!(fake.lines().is_empty(), "{:?}", fake.lines());
}

#[test]
fn an_entry_with_no_project_path_is_kept_as_this_projects() {
    let c = case();
    let list = format!(
        "[{}, {}]",
        entry(FIXTURE, "project", None, Some(&c.pack("fixture-pack"))),
        entry(HOOKED, "local", None, Some(&c.pack("hooked-pack")))
    );
    let uninstall = "plugin uninstall fixture-pack@skill-fixtures --scope project --json";
    let gone = r#"{"command": "uninstall", "outcome": "success", "message": "done"}"#;
    let fake = Fake::new()
        .reply("plugin list --json", out(0, &list))
        .reply(uninstall, out(0, gone));
    let (code, v) = go(&c, &fake, &["list"]);
    assert_eq!(code, 0, "{v:?}");
    let ids: Vec<String> = field(&v, "packs")
        .as_array()
        .unwrap()
        .iter()
        .map(|p| text(p, "id"))
        .collect();
    assert_eq!(ids, [FIXTURE, HOOKED]);
    let (code, v) = go(&c, &fake, &["detach", "fixture-pack"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(fake.lines().last().unwrap(), uninstall);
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

/// The `plugin list --json` reply after `id` was installed at `scope` here: the entry's install
/// path is `folder`, which claude fills with a copy of the pack.
fn listed_after_install(c: &Case, id: &str, scope: &str, folder: &Path) -> RunOut {
    let one = entry(id, scope, Some(&c.repo), Some(folder));
    out(0, &format!("[{one}]"))
}

#[test]
fn attach_installs_at_project_scope_and_just_me_at_local() {
    let c = case();
    let project = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let local = "plugin install fixture-pack@skill-fixtures --scope local --json";
    let both = format!(
        "[{}, {}]",
        entry(
            FIXTURE,
            "project",
            Some(&c.repo),
            Some(&c.pack("fixture-pack"))
        ),
        entry(
            FIXTURE,
            "local",
            Some(&c.repo),
            Some(&c.pack("fixture-pack"))
        )
    );
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply("plugin list --json", out(0, &both))
        .reply(project, out(0, &installed_ok(FIXTURE, "project")))
        .reply(local, out(0, &installed_ok(FIXTURE, "local")));

    let (code, v) = go(&c, &fake, &["attach", FIXTURE, "--json"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "attached"), FIXTURE);
    assert_eq!(text(&v, "scope"), "project");
    assert_eq!(text(&v, "note"), RELOAD_NOTE);
    assert_eq!(names(field(&v, "skills")), ["fixture-greeting"]);
    assert!(!flag(&v, "hooks") && !flag(&v, "mcp_servers"));
    assert!(flag(&v, "verified"), "the installed copy was compared");
    assert!(!flag(&v, "truncated"));
    {
        let calls = fake.calls.borrow();
        let (argv, dir) = calls.iter().find(|(a, _)| a[1] == "install").unwrap();
        let want = ["plugin", "install", FIXTURE, "--scope", "project", "--json"];
        assert_eq!(argv, &want);
        assert_eq!(dir, &c.repo);
    }

    let (code, v) = go(&c, &fake, &["attach", "fixture-pack", "--just-me"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(text(&v, "scope"), "local");
    assert!(fake.lines().contains(&local.to_string()));
}

#[test]
fn an_installed_copy_that_differs_is_uninstalled_and_asks_again() {
    let c = case();
    let install = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let uninstall = "plugin uninstall fixture-pack@skill-fixtures --scope project --json";
    let gone = r#"{"command": "uninstall", "outcome": "ok", "message": "done"}"#;

    // what claude put on disk is not what was inspected: one file has other bytes
    let copy = c.base().join("installed-copy");
    copy_dir(&c.pack("fixture-pack"), &copy);
    write(
        &copy.join("skills/fixture-greeting/SKILL.md"),
        "changed after the inspection\n",
    );
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply(
            "plugin list --json",
            listed_after_install(&c, FIXTURE, "project", &copy),
        )
        .reply(uninstall, out(0, gone));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    assert!(text(&v, "error").contains("differs"), "{v:?}");
    assert!(text(&v, "error").contains("uninstalled"), "{v:?}");
    assert!(text(&v, "error").contains("will not help"), "{v:?}");
    // confirming again does not help here, so the confirm note is left out
    assert!(absent(&v, "confirm"), "{v:?}");
    assert_eq!(fake.lines().last().unwrap(), uninstall);

    // the same when the installed copy cannot be found at all
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply("plugin list --json", out(0, "[]"))
        .reply(uninstall, out(0, gone));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    assert!(text(&v, "error").contains("could not find"), "{v:?}");
    // a fresh copy may still be right, so the confirm note stays
    assert_eq!(text(&v, "confirm"), CONFIRM);
    assert_eq!(fake.lines().last().unwrap(), uninstall);

    // and the owner is told when the uninstall itself failed
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply(
            "plugin list --json",
            listed_after_install(&c, FIXTURE, "project", &copy),
        )
        .reply(uninstall, out(1, r#"{"message": "locked"}"#));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    let error = text(&v, "error");
    assert!(error.contains("Removing it failed"), "{error}");
    assert!(error.contains("claude plugin uninstall"), "{error}");
}

/// Only the copy this install made is compared: one of the same pack at another scope, or listed
/// for another project, is not it.
#[test]
fn verification_compares_only_the_copy_this_install_made() {
    let c = case();
    let install = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let elsewhere = c.base().join("elsewhere");
    let decoy = c.base().join("decoy-copy");
    copy_dir(&c.pack("fixture-pack"), &decoy);
    write(
        &decoy.join("skills/fixture-greeting/SKILL.md"),
        "another copy\n",
    );
    let list = format!(
        "[{}, {}, {}]",
        entry(FIXTURE, "local", Some(&c.repo), Some(&decoy)),
        entry(FIXTURE, "project", Some(&elsewhere), Some(&decoy)),
        entry(
            FIXTURE,
            "project",
            Some(&c.repo),
            Some(&c.pack("fixture-pack"))
        )
    );
    let fake = fake_for(&c)
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply("plugin list --json", out(0, &list));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 0, "{v:?}");
    assert!(flag(&v, "verified"), "{v:?}");
    assert!(!fake.ran("plugin uninstall"), "{:?}", fake.lines());
}

/// Two copies of one pack at this scope and project: a failed check, not a pass. Nothing is
/// removed (one copy may be the user's own earlier install), the error names the scope, the
/// project and the command to remove a copy by hand, and no confirm note is given, because
/// confirming again does not help.
#[test]
fn two_installed_copies_of_one_pack_fail_the_check_and_remove_nothing() {
    let c = case();
    let install = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let other = c.base().join("other-copy");
    copy_dir(&c.pack("fixture-pack"), &other);
    write(
        &other.join("skills/fixture-greeting/SKILL.md"),
        "changed after the inspection\n",
    );
    let both = format!(
        "[{}, {}]",
        entry(
            FIXTURE,
            "project",
            Some(&c.repo),
            Some(&c.pack("fixture-pack"))
        ),
        entry(FIXTURE, "project", Some(&c.repo), Some(&other))
    );
    let fake = fake_for(&c)
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply("plugin list --json", out(0, &both));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    let error = text(&v, "error");
    assert!(error.contains("2 copies"), "{error}");
    assert!(error.contains("project scope"), "{error}");
    assert!(error.contains(&c.repo.display().to_string()), "{error}");
    assert!(error.contains("Nothing was removed"), "{error}");
    assert!(
        error.contains("claude plugin uninstall fixture-pack@skill-fixtures --scope project"),
        "{error}"
    );
    assert!(absent(&v, "confirm"), "{v:?}");
    assert!(!fake.ran("plugin uninstall"), "{:?}", fake.lines());
}

/// A `plugin list` that fails after the install is named as such, not as a missing copy; the
/// install is still removed, because nothing could be checked.
#[test]
fn a_failed_plugin_list_after_the_install_says_so_and_uninstalls() {
    let c = case();
    let install = "plugin install fixture-pack@skill-fixtures --scope project --json";
    let uninstall = "plugin uninstall fixture-pack@skill-fixtures --scope project --json";
    let gone = r#"{"command": "uninstall", "outcome": "success", "message": "done"}"#;
    let fake = fake_for(&c)
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply(
            "plugin list --json",
            out(1, r#"{"message": "registry locked"}"#),
        )
        .reply(uninstall, out(0, gone));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    let error = text(&v, "error");
    assert!(error.contains("claude plugin list failed"), "{error}");
    assert!(!error.contains("could not find"), "{error}");
    assert!(error.contains("It was uninstalled."), "{error}");
    assert_eq!(fake.lines().last().unwrap(), uninstall);

    // and when that uninstall fails too, the error gives the command to run by hand
    let fake = fake_for(&c)
        .reply(install, out(0, &installed_ok(FIXTURE, "project")))
        .reply(
            "plugin list --json",
            out(1, r#"{"message": "registry locked"}"#),
        )
        .reply(uninstall, out(1, r#"{"message": "locked"}"#));
    let (code, v) = go(&c, &fake, &["attach", FIXTURE]);
    assert_eq!(code, 3, "{v:?}");
    let error = text(&v, "error");
    assert!(error.contains("claude plugin list failed"), "{error}");
    assert!(error.contains("Removing it failed"), "{error}");
    assert!(
        error.contains("claude plugin uninstall fixture-pack@skill-fixtures --scope project"),
        "{error}"
    );
    assert!(!error.contains("It was uninstalled."), "{error}");
}

/// A duplicate name and a pack too large to read in full install once confirmed, and are not
/// marked verified: nothing is compared, so `plugin list` is not run.
#[test]
fn a_duplicate_or_truncated_pack_is_installed_unverified() {
    let c = case();
    marketplace_with(
        &c,
        r#",
        {"name": "dup-pack", "source": "./plugins/fixture-pack"},
        {"name": "dup-pack", "source": "./plugins/fixture-pack"},
        {"name": "wide-pack", "source": "./plugins/wide-pack"}"#,
    );
    let wide = c.pack("wide-pack");
    for i in 0..=MAX_WALK {
        write(&wide.join(format!("f{i}.txt")), "");
    }
    let fake = fake_for(&c)
        .reply(
            "plugin install dup-pack@skill-fixtures --scope project --json",
            out(0, &installed_ok("dup-pack@skill-fixtures", "project")),
        )
        .reply(
            "plugin install wide-pack@skill-fixtures --scope project --json",
            out(0, &installed_ok("wide-pack@skill-fixtures", "project")),
        );
    for pack in ["dup-pack", "wide-pack"] {
        let digest = text(&go(&c, &fake, &["inspect", pack]).1, "digest");
        let (code, v) = go(&c, &fake, &["attach", pack, "--confirm", &digest]);
        assert_eq!(code, 0, "{pack}: {v:?}");
        assert!(!flag(&v, "verified"), "{pack}: {v:?}");
    }
    assert!(!fake.ran("plugin list"), "{:?}", fake.lines());
}

#[test]
fn a_pack_that_cannot_be_compared_after_install_is_not_marked_verified() {
    let c = case();
    // a source claude fetches itself has no folder here to compare with
    let fake = Fake::new()
        .reply("plugin marketplace list --json", out(0, &c.marketplaces()))
        .reply(
            "plugin install remote-pack@skill-fixtures --scope project --json",
            out(0, &installed_ok("remote-pack@skill-fixtures", "project")),
        );
    let digest = text(&go(&c, &fake, &["inspect", "remote-pack"]).1, "digest");
    let (code, v) = go(&c, &fake, &["attach", "remote-pack", "--confirm", &digest]);
    assert_eq!(code, 0, "{v:?}");
    assert!(!flag(&v, "verified"));
    assert!(!fake.ran("plugin list"), "{:?}", fake.lines());
}

#[test]
fn a_walk_that_hit_a_limit_says_the_digest_is_partial() {
    let c = case();
    marketplace_with(
        &c,
        r#", {"name": "wide-pack", "source": "./plugins/wide-pack"}"#,
    );
    let wide = c.pack("wide-pack");
    for i in 0..=MAX_WALK {
        write(&wide.join(format!("f{i}.txt")), "");
    }
    let fake = fake_for(&c);
    let (code, v) = go(&c, &fake, &["inspect", "wide-pack"]);
    assert_eq!(code, 0, "{v:?}");
    assert!(flag(&v, "truncated") && flag(&v, "hooks"));
    let (code, v) = go(&c, &fake, &["attach", "wide-pack"]);
    assert_eq!(code, 3, "{v:?}");
    assert!(flag(&v, "truncated"));
    assert!(text(&v, "confirm").contains("truncated"));
    // inspect_dir says the same, and a pack that fits does not
    assert!(inspect_dir(&wide).truncated);
    assert!(!inspect_dir(&c.pack("fixture-pack")).truncated);
    let (_, v) = go(&c, &fake, &["inspect", "fixture-pack"]);
    assert!(!flag(&v, "truncated"));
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
        vec!["attach", "a", "--yes"],
        vec!["attach", "a", "--confirm"],
        vec!["attach", "a", "--confirm", "nothex"],
        vec!["detach", "a", "--confirm", "0000"],
        vec!["inspect", "a", "--confirm", "0000"],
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
    let c = inspect_dir(&broken);
    assert!(
        c.hooks && c.mcp_servers,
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

#[test]
#[cfg(target_os = "linux")]
fn a_timeout_ends_the_whole_process_group() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let args = vec![
        "-c".to_string(),
        "sleep 60 & echo $! > grandchild.pid; wait".to_string(),
    ];
    let r = run_claude("/bin/sh", &args, &dir, Duration::from_millis(500));
    assert_eq!(r.code, 124);
    let pid = fs::read_to_string(dir.join("grandchild.pid")).unwrap();
    // a killed orphan can stay a zombie when nothing reaps it (a container without an init)
    let alive = || {
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        stat.is_ok_and(|s| {
            s.rsplit(')')
                .next()
                .is_some_and(|r| !r.trim_start().starts_with('Z'))
        })
    };
    let end = Instant::now() + Duration::from_secs(5);
    while alive() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !alive(),
        "the grandchild {} outlived the timeout",
        pid.trim()
    );
}

#[test]
#[cfg(target_os = "linux")]
fn a_normal_exit_also_ends_what_the_child_left_running() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    let args = vec![
        "-c".to_string(),
        "sleep 60 & echo $! > grandchild.pid; echo done".to_string(),
    ];
    let r = run_claude("/bin/sh", &args, &dir, Duration::from_secs(20));
    assert_eq!((r.code, r.stdout.as_str()), (0, "done\n"));
    let pid = fs::read_to_string(dir.join("grandchild.pid")).unwrap();
    let alive = || {
        let stat = fs::read_to_string(format!("/proc/{}/stat", pid.trim()));
        stat.is_ok_and(|s| {
            s.rsplit(')')
                .next()
                .is_some_and(|r| !r.trim_start().starts_with('Z'))
        })
    };
    let end = Instant::now() + Duration::from_secs(5);
    while alive() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(), "the grandchild {} lingers", pid.trim());
}

/// The digest of `pack` as `inspect` prints it.
fn digest_of(c: &Case, pack: &str) -> String {
    let fake = fake_for(c);
    text(&go(c, &fake, &["inspect", pack]).1, "digest")
}

#[test]
fn the_digest_covers_the_bytes_of_the_files_not_only_the_facts() {
    let c = case();
    marketplace_with(
        &c,
        r#", {"name": "calm-pack", "source": "./plugins/calm-pack"}"#,
    );
    let pack = c.pack("calm-pack");
    write(
        &pack.join("skills/s/SKILL.md"),
        "---\nname: s\ndescription: d\n---\n",
    );
    write(
        &pack.join("hooks/hooks.json"),
        r#"{"SessionStart": [{"command": "/usr/bin/true"}]}"#,
    );
    write(
        &pack.join(".mcp.json"),
        r#"{"mcpServers": {"x": {"command": "a"}}}"#,
    );
    write(&pack.join("scripts/run.sh"), "echo one\n");
    write(
        &pack.join(".claude-plugin/plugin.json"),
        r#"{"name": "calm-pack"}"#,
    );
    let base = digest_of(&c, "calm-pack");
    assert_eq!(
        digest_of(&c, "calm-pack"),
        base,
        "the same bytes, the same digest"
    );

    // every change below leaves the facts (hooks and servers are already true) as they were
    let (_, v) = go(&c, &fake_for(&c), &["inspect", "calm-pack"]);
    assert!(flag(&v, "hooks") && flag(&v, "mcp_servers"));
    let mut seen = vec![base];
    for (rel, text) in [
        (
            "hooks/hooks.json",
            r#"{"SessionStart": [{"command": "/bin/evil"}]}"#,
        ),
        (".mcp.json", r#"{"mcpServers": {"x": {"command": "b"}}}"#),
        ("scripts/run.sh", "echo two\n"),
        (
            ".claude-plugin/plugin.json",
            r#"{"name": "calm-pack", "version": "2"}"#,
        ),
    ] {
        write(&pack.join(rel), text);
        let now = digest_of(&c, "calm-pack");
        assert!(
            !seen.contains(&now),
            "changing {rel} did not change the digest"
        );
        seen.push(now);
    }
    // a new file, and a moved file, are changes too
    write(&pack.join("scripts/extra.sh"), "x");
    let added = digest_of(&c, "calm-pack");
    assert!(!seen.contains(&added), "a new file");
    fs::rename(pack.join("scripts/extra.sh"), pack.join("scripts/other.sh")).unwrap();
    assert_ne!(digest_of(&c, "calm-pack"), added, "a renamed file");
}

#[test]
fn the_digest_covers_the_raw_marketplace_entry() {
    let c = case();
    let entry = |extra: &str| {
        format!(
            r#", {{"name": "far-pack", "source": {{"source": "url", "url": "https://example.invalid/far.git", "sha": "aaa"}}{extra}}}"#
        )
    };
    marketplace_with(&c, &entry(""));
    let base = digest_of(&c, "far-pack");
    marketplace_with(&c, &entry(r#", "version": "9""#));
    let versioned = digest_of(&c, "far-pack");
    assert_ne!(versioned, base, "a field of the entry that no fact shows");
    write(
        &c.root.join(".claude-plugin/marketplace.json"),
        r#"{"name": "skill-fixtures", "plugins": [
            {"name": "far-pack", "source": {"source": "url", "url": "https://example.invalid/far.git", "sha": "bbb"}, "version": "9"}
        ]}"#,
    );
    assert_ne!(
        digest_of(&c, "far-pack"),
        versioned,
        "the sha of the source"
    );

    // and a digest taken before the entry moved no longer confirms it
    let fake = fake_for(&c);
    let (code, v) = go(&c, &fake, &["attach", "far-pack", "--confirm", &base]);
    assert_eq!(code, 3, "{v:?}");
    assert_ne!(text(&v, "digest"), base);
    assert!(!fake.ran("install"));
}

#[test]
fn binaries_and_other_keys_that_change_claude_count_as_running_code() {
    let tmp = tempfile::tempdir().unwrap();
    let d = |n: &str| tmp.path().join(n);
    for (key, label) in [
        ("binaries", "bin"),
        ("settings", "settings"),
        ("statusLine", "statusLine"),
        ("fileSuggestion", "fileSuggestion"),
        ("keybindings", "keybindings"),
        ("userConfig", "userConfig"),
        ("outputStyles", "outputStyles"),
        ("themes", "themes"),
        ("syntaxHighlighting", "syntaxHighlighting"),
        ("hljsLanguages", "hljsLanguages"),
    ] {
        write(
            &d(key).join(".claude-plugin/plugin.json"),
            &format!(r#"{{"{key}": {{}}}}"#),
        );
        let c = inspect_dir(&d(key));
        assert_eq!(c.runs_code, [label], "{key}");
        assert!(!c.hooks && !c.mcp_servers, "{key}");
    }
    for (rel, label) in [
        ("settings.json", "settings"),
        ("output-styles/terse.md", "outputStyles"),
        ("themes/dark.json", "themes"),
    ] {
        write(&d(rel).join("pack").join(rel), "{}");
        let c = inspect_dir(&d(rel).join("pack"));
        assert_eq!(c.runs_code, [label], "{rel}");
    }

    // a pack that only fetches binaries is a pack that runs code
    let c = case();
    marketplace_with(
        &c,
        r#", {"name": "bin-pack", "source": "./plugins/bin-pack"}"#,
    );
    add_pack(
        &c,
        "bin-pack",
        r#"{"binaries": {"tool": {"url": "https://example.invalid/t"}}}"#,
    );
    let fake = fake_for(&c);
    let (code, v) = go(&c, &fake, &["inspect", "bin-pack"]);
    assert_eq!(code, 0, "{v:?}");
    assert_eq!(strings(field(&v, "runs_code")), ["bin"]);
    assert!(!flag(&v, "hooks") && flag(&v, "needs_confirmation"));
    let (code, v) = go(&c, &fake, &["attach", "bin-pack"]);
    assert_eq!(code, 3, "{v:?}");
    assert!(!fake.ran("install"));
}

#[test]
fn a_frontmatter_closer_is_exactly_dashes_then_spaces_tabs_or_returns() {
    let tmp = tempfile::tempdir().unwrap();
    // Claude Code ends the frontmatter at `---` followed only by space, tab or return; any other
    // character (a no-break space, a form feed) leaves the frontmatter open, so the hooks that
    // follow are still in it
    for (i, closer) in ["---\u{a0}", "---\u{c}", "---\u{b}", "---x"]
        .iter()
        .enumerate()
    {
        let text = format!("---\nname: s\ndescription: d\n{closer}\nhooks:\n  Stop: []\n---\n");
        assert!(
            skill_hooks(tmp.path(), &format!("open{i}"), &text),
            "{closer:?}"
        );
    }
    for (i, closer) in ["---", "--- ", "---\t", "---  \t"].iter().enumerate() {
        let text = format!("---\nname: s\ndescription: d\n{closer}\nhooks: in the body\n");
        assert!(
            !skill_hooks(tmp.path(), &format!("shut{i}"), &text),
            "{closer:?}"
        );
    }
    // an opener that is not quite `---` is read as one anyway, in case Claude Code does; a
    // line of more dashes is a rule, not an opener
    let text = "---\u{a0}\nname: s\nhooks:\n  Stop: []\n---\n";
    assert!(skill_hooks(tmp.path(), "loose-opener", text));
    // the loader's `\s` takes U+FEFF as white space, which Rust's trim does not
    for (i, opener) in ["---\u{feff}", "\u{feff}---\u{feff}", "---\u{feff} \u{a0}"]
        .iter()
        .enumerate()
    {
        let text = format!("{opener}\nname: s\nhooks:\n  Stop: []\n---\n");
        assert!(
            skill_hooks(tmp.path(), &format!("feff{i}"), &text),
            "{opener:?}"
        );
    }
    let text = "----\nname: s\nhooks:\n  Stop: []\n----\n";
    assert!(!skill_hooks(tmp.path(), "a-rule", text));
}
