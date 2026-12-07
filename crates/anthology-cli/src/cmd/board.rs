//! `anthology board github preview|apply [--cwd DIR] [--repo OWNER/REPO]
//! [--workflow labels|server-command|release|reminders]... [--no-templates] [--plugin-root DIR]`:
//! puts the Anthology board labels, templates and (opt-in) workflows into a GitHub repo.
//!
//! The files come from the plugin at run time: `board/github/` under the plugin root
//! (`--plugin-root`, else `$CLAUDE_PLUGIN_ROOT`, else the folder above the binary's `bin/`).
//!
//! Like `anthology setup`, `preview` shows everything and changes nothing, and `apply` does it
//! after the user agrees. Both print one JSON object on stdout. A refusal (bad arguments, no `gh`,
//! `gh` not signed in, assets missing, and for `apply` a dirty tree, a detached HEAD or an
//! existing `chore/anthology-board`) is `{"ok": false, "errors": [...]}` with exit 1, and `apply`
//! changes nothing before it refuses. `preview` lists those `apply` blockers under `blockers` and
//! exits 0.
//!
//! `apply` creates the missing labels with `gh label create` (never `--force`, never an edit or a
//! delete of an existing label), then a new branch `chore/anthology-board` from the current HEAD
//! (never a write on the current branch), writes the files that are missing, commits them and
//! stops: it never pushes. A file that exists and differs is skipped and listed. If the commit
//! fails, the branch and the files are taken back out. `gh` and `git` output is never printed
//! beyond one trimmed error line, and nothing here needs the `project` token scope.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anthology_core::Env;
use anthology_core::git::{self, Git, GitOut, RealGit};
use anthology_pycompat::json::{self, Map, Value};

use super::Output;

const USAGE: &str = "usage: anthology board github preview|apply [--cwd DIR] [--repo OWNER/REPO] [--workflow labels|server-command|release|reminders]... [--no-templates] [--plugin-root DIR]";

const BRANCH: &str = "chore/anthology-board";
const WORKFLOWS: [&str; 4] = ["labels", "server-command", "release", "reminders"];
const LABEL_LIMIT: usize = 200;
const GH_TIMEOUT: Duration = Duration::from_secs(60);
const GIT_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_ASSET_BYTES: u64 = 256 << 10;

pub fn run(args: &[OsString], _stdin: &mut dyn Read) -> Output {
    run_with(
        args,
        &Env::from_process(),
        std::env::current_dir().ok(),
        std::env::current_exe().ok(),
    )
}

struct Args {
    apply: bool,
    cwd: Option<PathBuf>,
    repo: Option<String>,
    workflows: Vec<&'static str>,
    templates: bool,
    plugin_root: Option<PathBuf>,
}

fn run_with(
    args: &[OsString],
    env: &Env,
    current_dir: Option<PathBuf>,
    exe: Option<PathBuf>,
) -> Output {
    let parsed = match parse(args) {
        Ok(parsed) => parsed,
        Err(message) => return refusal(vec![message]),
    };
    let cwd = match (&parsed.cwd, current_dir) {
        (Some(cwd), Some(base)) => base.join(cwd),
        (Some(cwd), None) => cwd.clone(),
        (None, Some(base)) => base,
        (None, None) => return refusal(vec!["cannot tell the current folder; pass --cwd".into()]),
    };
    match execute(&parsed, env, &cwd, exe.as_deref()) {
        Ok(doc) => reply(0, &doc),
        Err(errors) => refusal(errors),
    }
}

fn reply(code: i32, doc: &Value) -> Output {
    let mut text = json::dumps(doc, &json::INDENT2);
    text.push('\n');
    Output {
        stdout: text.into_bytes(),
        code,
        ..Output::default()
    }
}

/// `{"ok": false, "errors": [...]}` and exit 1.
fn refusal(errors: Vec<String>) -> Output {
    reply(
        1,
        &obj(vec![("ok", Value::Bool(false)), ("errors", list(&errors))]),
    )
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Value::Object(map)
}

fn text(s: &str) -> Value {
    Value::Str(s.to_string())
}

fn list(items: &[String]) -> Value {
    Value::Array(items.iter().map(|s| text(s)).collect())
}

fn value<'a>(it: &mut impl Iterator<Item = &'a OsString>, flag: &str) -> Result<String, String> {
    it.next()
        .and_then(|v| v.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{flag} needs a value (UTF-8 text)"))
}

fn once<T>(slot: &mut Option<T>, flag: &str, new: T) -> Result<(), String> {
    match slot.replace(new) {
        Some(_) => Err(format!("{flag} was given twice")),
        None => Ok(()),
    }
}

fn parse(args: &[OsString]) -> Result<Args, String> {
    let mut it = args.iter();
    match it.next().and_then(|a| a.to_str()) {
        Some("github") => {}
        Some(other) => return Err(format!("unknown command: board {other}\n{USAGE}")),
        None => return Err(USAGE.to_string()),
    }
    let apply = match it.next().and_then(|a| a.to_str()) {
        Some("preview") => false,
        Some("apply") => true,
        Some(other) => return Err(format!("unknown command: board github {other}\n{USAGE}")),
        None => return Err(USAGE.to_string()),
    };
    let mut parsed = Args {
        apply,
        cwd: None,
        repo: None,
        workflows: Vec::new(),
        templates: true,
        plugin_root: None,
    };
    let mut chosen: BTreeSet<String> = BTreeSet::new();
    while let Some(arg) = it.next() {
        match arg.to_str() {
            Some("--cwd") => once(&mut parsed.cwd, "--cwd", value(&mut it, "--cwd")?.into())?,
            Some("--plugin-root") => once(
                &mut parsed.plugin_root,
                "--plugin-root",
                value(&mut it, "--plugin-root")?.into(),
            )?,
            Some("--repo") => {
                let repo = value(&mut it, "--repo")?;
                if !valid_repo(&repo) {
                    return Err(format!("--repo needs OWNER/REPO, not {repo:?}"));
                }
                once(&mut parsed.repo, "--repo", repo)?;
            }
            Some("--workflow") => {
                let name = value(&mut it, "--workflow")?;
                if !WORKFLOWS.contains(&name.as_str()) {
                    return Err(format!(
                        "unknown workflow {name:?}: use {}",
                        WORKFLOWS.join(", ")
                    ));
                }
                chosen.insert(name);
            }
            Some("--no-templates") => parsed.templates = false,
            _ => {
                return Err(format!(
                    "unknown argument {:?}\n{USAGE}",
                    arg.to_string_lossy()
                ));
            }
        }
    }
    parsed.workflows = WORKFLOWS
        .iter()
        .copied()
        .filter(|w| chosen.contains(*w))
        .collect();
    Ok(parsed)
}

/// `OWNER/REPO` with the characters GitHub allows.
fn valid_repo(repo: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    };
    matches!(repo.split_once('/'), Some((o, r)) if part(o) && part(r))
}

// ---- assets -----------------------------------------------------------------------------------

struct Label {
    name: String,
    color: String,
    description: String,
}

/// What a file is for: the commit subject and the PR title name the kinds that were written.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Labels,
    Templates,
    Workflows,
}

/// A file to put in the repo: its path relative to the repo root and its content.
struct Asset {
    path: String,
    bytes: Vec<u8>,
    exec: bool,
    kind: Kind,
}

struct Assets {
    dir: PathBuf,
    labels: Vec<Label>,
    files: Vec<Asset>,
}

fn plugin_root(args: &Args, env: &Env, exe: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(root) = &args.plugin_root {
        return Ok(root.clone());
    }
    if let Some(root) = env.get_os("CLAUDE_PLUGIN_ROOT").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(root));
    }
    exe.and_then(Path::parent)
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or_else(|| "cannot find the plugin folder; pass --plugin-root".to_string())
}

fn load_assets(args: &Args, env: &Env, exe: Option<&Path>) -> Result<Assets, String> {
    let dir = plugin_root(args, env, exe)?.join("board/github");
    if !dir.is_dir() {
        return Err(format!(
            "the Anthology board files are not at {}; update the anthology plugin, or pass --plugin-root",
            dir.display()
        ));
    }
    let mut files = Vec::new();
    let labels_bytes = read_asset(&dir, "labels.json")?;
    let labels = parse_labels(&labels_bytes)?;
    files.push(asset(
        ".github/anthology-labels.json",
        labels_bytes,
        false,
        Kind::Labels,
    ));
    if args.templates {
        let template = read_asset(&dir, "pull_request_template.md")?;
        files.push(asset(
            ".github/pull_request_template.md",
            template,
            false,
            Kind::Templates,
        ));
        let issue_templates = list_dir(&dir.join("ISSUE_TEMPLATE"), "md")?;
        if issue_templates.is_empty() {
            return Err(format!("{} holds no ISSUE_TEMPLATE/*.md", dir.display()));
        }
        for name in issue_templates {
            let bytes = read_asset(&dir, &format!("ISSUE_TEMPLATE/{name}"))?;
            files.push(asset(
                &format!(".github/ISSUE_TEMPLATE/{name}"),
                bytes,
                false,
                Kind::Templates,
            ));
        }
    }
    for name in &args.workflows {
        let bytes = read_asset(&dir, &format!("workflows/{name}.yml"))
            .or_else(|_| read_asset(&dir, &format!("workflows/anthology-board-{name}.yml")))
            .map_err(|_| {
                format!(
                    "the workflow {name} is missing from {}/workflows",
                    dir.display()
                )
            })?;
        files.push(asset(
            &format!(".github/workflows/anthology-board-{name}.yml"),
            bytes,
            false,
            Kind::Workflows,
        ));
    }
    if !args.workflows.is_empty() {
        for name in list_dir(&dir.join("scripts"), "sh")? {
            let bytes = read_asset(&dir, &format!("scripts/{name}"))?;
            files.push(asset(
                &format!(".github/anthology/scripts/{name}"),
                bytes,
                true,
                Kind::Workflows,
            ));
        }
    }
    Ok(Assets { dir, labels, files })
}

fn asset(path: &str, bytes: Vec<u8>, exec: bool, kind: Kind) -> Asset {
    Asset {
        path: path.to_string(),
        bytes,
        exec,
        kind,
    }
}

/// A plain file (not a link) of at most 256 KiB.
fn read_asset(dir: &Path, rel: &str) -> Result<Vec<u8>, String> {
    let path = dir.join(rel);
    let missing = || format!("{rel} is missing from {}", dir.display());
    let meta = fs::symlink_metadata(&path).map_err(|_| missing())?;
    if !meta.is_file() {
        return Err(missing());
    }
    if meta.len() > MAX_ASSET_BYTES {
        return Err(format!("{rel} in {} is too large", dir.display()));
    }
    fs::read(&path).map_err(|e| format!("cannot read {rel} in {}: {e}", dir.display()))
}

/// The names of the plain files `*.<ext>` in `dir`, sorted. A missing folder holds none.
fn list_dir(dir: &Path, ext: &str) -> Result<Vec<String>, String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let plain = entry.file_type().is_ok_and(|t| t.is_file())
            && !name.starts_with('.')
            && name.ends_with(&format!(".{ext}"))
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
        if plain {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// `labels.json`: a list of `{"name", "color", "description"}`, or `{"labels": [...]}`.
fn parse_labels(bytes: &[u8]) -> Result<Vec<Label>, String> {
    let bad = |why: String| format!("labels.json: {why}");
    let doc = std::str::from_utf8(bytes)
        .map_err(|_| bad("not UTF-8".into()))
        .and_then(|t| json::loads(t).map_err(|e| bad(format!("not JSON ({})", e.msg))))?;
    let items = doc
        .as_array()
        .or_else(|| doc.as_object()?.get("labels")?.as_array())
        .ok_or_else(|| bad("needs a list of labels".into()))?;
    let mut labels: Vec<Label> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let field = |k: &str| {
            item.as_object()
                .and_then(|m| m.get(k))
                .and_then(Value::as_str)
        };
        let name = field("name").ok_or_else(|| bad(format!("label {i} has no name")))?;
        let color = field("color").ok_or_else(|| bad(format!("label {name:?} has no color")))?;
        let description = field("description").unwrap_or("");
        let color = color.strip_prefix('#').unwrap_or(color);
        let plain = |s: &str| !s.chars().any(char::is_control);
        if name.is_empty() || name.chars().count() > 50 || name.starts_with('-') || !plain(name) {
            return Err(bad(format!("label name {name:?} is not allowed")));
        }
        if color.len() != 6 || !color.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad(format!("label {name:?} needs a 6-digit hex color")));
        }
        if description.chars().count() > 100 || !plain(description) {
            return Err(bad(format!("label {name:?} has a bad description")));
        }
        if labels.iter().any(|l| l.name.eq_ignore_ascii_case(name)) {
            return Err(bad(format!("label {name:?} is listed twice")));
        }
        labels.push(Label {
            name: name.to_string(),
            color: color.to_string(),
            description: description.to_string(),
        });
    }
    Ok(labels)
}

// ---- git --------------------------------------------------------------------------------------

fn git_run(env: &Env, cwd: &Path, args: &[&str]) -> Result<GitOut, String> {
    RealGit::with_timeout(GIT_TIMEOUT)
        .run(env, cwd, args)
        .ok_or_else(|| "git is not installed or did not answer".to_string())
}

fn git_ok(env: &Env, cwd: &Path, args: &[&str]) -> Result<String, String> {
    let out = git_run(env, cwd, args)?;
    if out.code == 0 {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(format!(
            "git {} failed: {}",
            args.first().unwrap_or(&""),
            first_line(&String::from_utf8_lossy(&out.stderr))
        ))
    }
}

/// The first non-empty line, without control characters, at most 200 characters.
fn first_line(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("no message")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect()
}

struct Checkout {
    root: PathBuf,
    /// The branch HEAD is on; `None` when HEAD is detached.
    branch: Option<String>,
    /// Why `apply` would refuse.
    blockers: Vec<String>,
}

fn checkout(env: &Env, cwd: &Path) -> Result<Checkout, String> {
    let top = git_run(env, cwd, &["rev-parse", "--show-toplevel"])?;
    if top.code != 0 {
        return Err(format!("{} is not inside a git repository", cwd.display()));
    }
    let root = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
    let branch = git_run(env, &root, &["symbolic-ref", "--short", "-q", "HEAD"])?;
    let branch =
        (branch.code == 0).then(|| String::from_utf8_lossy(&branch.stdout).trim().to_string());
    let mut blockers = Vec::new();
    let status = git_ok(env, &root, &["status", "--porcelain"])?;
    if !status.is_empty() {
        blockers
            .push("the working tree has uncommitted changes; commit or stash them first".into());
    }
    if branch.is_none() {
        blockers.push("HEAD is detached; check out a branch first".into());
    }
    if git_run(env, &root, &["rev-parse", "--verify", "-q", "HEAD"])?.code != 0 {
        blockers.push("the repo has no commits yet; make one first".into());
    }
    let branch_ref = format!("refs/heads/{BRANCH}");
    if git_run(env, &root, &["rev-parse", "--verify", "-q", &branch_ref])?.code == 0 {
        blockers.push(format!(
            "the branch {BRANCH} already exists; finish or delete it first"
        ));
    }
    Ok(Checkout {
        root,
        branch,
        blockers,
    })
}

// ---- gh ---------------------------------------------------------------------------------------

struct Gh<'a> {
    bin: PathBuf,
    env: &'a Env,
    cwd: PathBuf,
}

struct GhOut {
    code: i32,
    stdout: String,
    stderr: String,
}

fn missing_gh() -> String {
    if cfg!(target_os = "macos") {
        "gh (the GitHub CLI) is not installed. Install it with: brew install gh".to_string()
    } else {
        "gh (the GitHub CLI) is not installed. Install it from https://cli.github.com/ (see its Linux install page for your system)".to_string()
    }
}

fn reader<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(1 << 20).read_to_end(&mut bytes);
        }
        let _ = sender.send(bytes);
    });
    receiver
}

fn finish(mut child: Child) -> Option<GhOut> {
    let out = reader(child.stdout.take());
    let err = reader(child.stderr.take());
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < GH_TIMEOUT => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    };
    let grace = Duration::from_secs(2);
    let stdout = out.recv_timeout(grace).ok()?;
    let stderr = err.recv_timeout(grace).ok()?;
    Some(GhOut {
        code: status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

impl<'a> Gh<'a> {
    fn find(env: &'a Env, cwd: PathBuf) -> Result<Gh<'a>, String> {
        let bin = git::find_on_absolute_path("gh", env.get_os("PATH")).ok_or_else(missing_gh)?;
        Ok(Gh { bin, env, cwd })
    }

    fn run(&self, args: &[&str]) -> Result<GhOut, String> {
        let child = Command::new(&self.bin)
            .args(args)
            .current_dir(&self.cwd)
            .env_clear()
            .envs(self.env.iter())
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start gh: {e}"))?;
        finish(child).ok_or_else(|| "gh did not answer in time".to_string())
    }

    /// Fails unless `gh` is signed in. Its output is never shown: it names the account.
    fn signed_in(&self) -> Result<(), String> {
        if self.run(&["auth", "status"])?.code == 0 {
            Ok(())
        } else {
            Err("gh is not signed in to GitHub. Run: gh auth login".to_string())
        }
    }

    fn repo_name(&self) -> Result<String, String> {
        let out = self.run(&["repo", "view", "--json", "nameWithOwner"])?;
        let fail = |why: String| {
            format!("gh cannot tell which GitHub repo this is ({why}); pass --repo OWNER/REPO")
        };
        if out.code != 0 {
            return Err(fail(first_line(&out.stderr)));
        }
        let doc = json::loads(&out.stdout).map_err(|_| fail("unreadable answer".into()))?;
        let name = doc
            .as_object()
            .and_then(|m| m.get("nameWithOwner"))
            .and_then(Value::as_str)
            .filter(|n| valid_repo(n))
            .ok_or_else(|| fail("no repo name in the answer".into()))?;
        Ok(name.to_string())
    }

    /// The repo's default branch, as GitHub says. `None` when `gh` cannot tell.
    fn default_branch(&self, repo: &str) -> Option<String> {
        let out = self
            .run(&["repo", "view", repo, "--json", "defaultBranchRef"])
            .ok()
            .filter(|o| o.code == 0)?;
        let doc = json::loads(&out.stdout).ok()?;
        let name = doc
            .as_object()?
            .get("defaultBranchRef")?
            .as_object()?
            .get("name")?
            .as_str()?;
        let plain =
            !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control);
        plain.then(|| name.to_string())
    }

    /// The label names the repo has now, and how many `gh` returned.
    fn label_names(&self, repo: &str) -> Result<Vec<String>, String> {
        let limit = LABEL_LIMIT.to_string();
        let out = self.run(&[
            "label", "list", "--json", "name", "--limit", &limit, "--repo", repo,
        ])?;
        if out.code != 0 {
            return Err(format!(
                "gh cannot list the labels: {}",
                first_line(&out.stderr)
            ));
        }
        let doc = json::loads(&out.stdout)
            .map_err(|_| "gh label list gave an unreadable answer".to_string())?;
        let items = doc
            .as_array()
            .ok_or_else(|| "gh label list gave an unreadable answer".to_string())?;
        Ok(items
            .iter()
            .filter_map(|i| i.as_object()?.get("name")?.as_str().map(str::to_string))
            .collect())
    }

    /// `true` when created, `false` when the label turned out to exist already.
    fn create_label(&self, repo: &str, label: &Label) -> Result<bool, String> {
        let mut args = vec!["label", "create", &label.name, "--color", &label.color];
        if !label.description.is_empty() {
            args.extend(["--description", &label.description]);
        }
        args.extend(["--repo", repo]);
        let out = self.run(&args)?;
        if out.code == 0 {
            Ok(true)
        } else if out.stderr.contains("already exists") {
            Ok(false)
        } else {
            Err(first_line(&out.stderr))
        }
    }
}

// ---- the plan ---------------------------------------------------------------------------------

enum FileState {
    Add,
    Unchanged,
    Skipped(&'static str),
}

/// Whether `asset` would be added to `root`: a link anywhere on its path, or a file that exists
/// and differs, is skipped and never followed or overwritten.
fn file_state(root: &Path, asset: &Asset) -> FileState {
    let parts: Vec<&str> = asset.path.split('/').collect();
    let mut at = root.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        at.push(part);
        let meta = match fs::symlink_metadata(&at) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return FileState::Add,
            Err(_) => return FileState::Skipped("cannot be read"),
        };
        if meta.file_type().is_symlink() {
            return FileState::Skipped("a link is in the way");
        }
        if i + 1 < parts.len() {
            if !meta.is_dir() {
                return FileState::Skipped("a file is in the way of a folder");
            }
        } else if !meta.is_file() {
            return FileState::Skipped("something that is not a file is in the way");
        } else if fs::read(&at).is_ok_and(|b| b == asset.bytes) {
            return FileState::Unchanged;
        } else {
            return FileState::Skipped("exists and differs");
        }
    }
    FileState::Add
}

struct Plan<'a> {
    repo: String,
    repo_source: &'static str,
    checkout: Checkout,
    create: Vec<&'a Label>,
    kept: Vec<String>,
    add: Vec<&'a Asset>,
    unchanged: Vec<String>,
    skipped: Vec<(String, &'static str)>,
    warnings: Vec<String>,
}

fn plan<'a>(
    args: &Args,
    assets: &'a Assets,
    checkout: Checkout,
    gh: &Gh<'_>,
) -> Result<Plan<'a>, String> {
    let (repo, repo_source) = match &args.repo {
        Some(repo) => (repo.clone(), "--repo"),
        None => (gh.repo_name()?, "gh"),
    };
    let existing = gh.label_names(&repo)?;
    let mut warnings = Vec::new();
    if existing.len() >= LABEL_LIMIT {
        warnings.push(format!(
            "the repo has {LABEL_LIMIT} or more labels, so the list may be cut short; a label that exists but was not listed is kept when its create call says so"
        ));
    }
    let (mut create, mut kept) = (Vec::new(), Vec::new());
    for label in &assets.labels {
        if existing.iter().any(|e| e.eq_ignore_ascii_case(&label.name)) {
            kept.push(label.name.clone());
        } else {
            create.push(label);
        }
    }
    let (mut add, mut unchanged, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    for file in &assets.files {
        match file_state(&checkout.root, file) {
            FileState::Add => add.push(file),
            FileState::Unchanged => unchanged.push(file.path.clone()),
            FileState::Skipped(why) => skipped.push((file.path.clone(), why)),
        }
    }
    Ok(Plan {
        repo,
        repo_source,
        checkout,
        create,
        kept,
        add,
        unchanged,
        skipped,
        warnings,
    })
}

fn execute(args: &Args, env: &Env, cwd: &Path, exe: Option<&Path>) -> Result<Value, Vec<String>> {
    let one = |e: String| vec![e];
    let assets = load_assets(args, env, exe).map_err(one)?;
    let checkout = checkout(env, cwd).map_err(one)?;
    let gh = Gh::find(env, checkout.root.clone()).map_err(one)?;
    gh.signed_in().map_err(one)?;
    let plan = plan(args, &assets, checkout, &gh).map_err(one)?;
    if args.apply {
        apply(args, env, &plan, &gh)
    } else {
        Ok(preview(args, &assets, &plan))
    }
}

fn path_list<'a>(paths: impl Iterator<Item = &'a Asset>) -> Value {
    Value::Array(paths.map(|a| text(&a.path)).collect())
}

fn skipped_list(skipped: &[(String, &str)]) -> Value {
    Value::Array(
        skipped
            .iter()
            .map(|(path, why)| obj(vec![("path", text(path)), ("reason", text(why))]))
            .collect(),
    )
}

fn workflow_names(args: &Args) -> Value {
    Value::Array(args.workflows.iter().map(|w| text(w)).collect())
}

fn preview(args: &Args, assets: &Assets, plan: &Plan<'_>) -> Value {
    let create = plan
        .create
        .iter()
        .map(|l| {
            obj(vec![
                ("name", text(&l.name)),
                ("color", text(&l.color)),
                ("description", text(&l.description)),
            ])
        })
        .collect();
    obj(vec![
        ("ok", Value::Bool(true)),
        ("mode", text("preview")),
        ("repo", text(&plan.repo)),
        ("repo_source", text(plan.repo_source)),
        ("assets", text(&assets.dir.to_string_lossy())),
        ("branch", text(BRANCH)),
        (
            "base",
            plan.checkout.branch.as_deref().map_or(Value::Null, text),
        ),
        (
            "labels",
            obj(vec![
                ("create", Value::Array(create)),
                ("kept", list(&plan.kept)),
            ]),
        ),
        (
            "files",
            obj(vec![
                ("add", path_list(plan.add.iter().copied())),
                ("unchanged", list(&plan.unchanged)),
                ("skipped", skipped_list(&plan.skipped)),
            ]),
        ),
        ("workflows", workflow_names(args)),
        ("blockers", list(&plan.checkout.blockers)),
        ("warnings", list(&plan.warnings)),
    ])
}

/// What the commit adds, named from the kinds of file written: "label list" when the labels file
/// is all there is, else "labels", "templates" and "workflows" for the kinds that are present.
fn what_was_added(files: &[&Asset]) -> String {
    let has = |kind: Kind| files.iter().any(|f| f.kind == kind);
    let mut parts = Vec::new();
    if has(Kind::Labels) {
        parts.push("labels");
    }
    if has(Kind::Templates) {
        parts.push("templates");
    }
    if has(Kind::Workflows) {
        parts.push("workflows");
    }
    let what = match parts.as_slice() {
        ["labels"] => "label list".to_string(),
        [one] => (*one).to_string(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
        [] => "files".to_string(),
    };
    format!("Anthology board {what}")
}

/// A shell word: plain text as it is, anything else in single quotes.
fn quote(s: &str) -> String {
    let plain = !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c));
    if plain {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

fn apply(args: &Args, env: &Env, plan: &Plan<'_>, gh: &Gh<'_>) -> Result<Value, Vec<String>> {
    if !plan.checkout.blockers.is_empty() {
        return Err(plan.checkout.blockers.clone());
    }
    let root = &plan.checkout.root;
    let mut created = Vec::new();
    let mut kept = plan.kept.clone();
    for label in &plan.create {
        match gh.create_label(&plan.repo, label) {
            Ok(true) => created.push(label.name.clone()),
            Ok(false) => kept.push(label.name.clone()),
            Err(why) => {
                let mut errors = vec![format!("could not create the label {}: {why}", label.name)];
                if !created.is_empty() {
                    errors.push(format!(
                        "labels created before it: {}; run apply again after fixing this, it keeps them",
                        created.join(", ")
                    ));
                }
                return Err(errors);
            }
        }
    }
    let base = plan.checkout.branch.clone().unwrap_or_default();
    let mut doc = vec![
        ("ok", Value::Bool(true)),
        ("mode", text("apply")),
        ("repo", text(&plan.repo)),
        ("repo_source", text(plan.repo_source)),
        (
            "labels",
            obj(vec![("created", list(&created)), ("kept", list(&kept))]),
        ),
    ];
    let skipped = skipped_list(&plan.skipped);
    let unchanged = list(&plan.unchanged);
    if plan.add.is_empty() {
        doc.push(("committed", Value::Bool(false)));
        doc.push((
            "files",
            obj(vec![
                ("added", Value::Array(Vec::new())),
                ("unchanged", unchanged),
                ("skipped", skipped),
            ]),
        ));
        doc.push(("workflows", workflow_names(args)));
        doc.push(("warnings", list(&plan.warnings)));
        doc.push(("note", text("no file needed adding, so no branch was made")));
        return Ok(obj(doc));
    }
    let what = what_was_added(&plan.add);
    let subject = format!("chore: add the {what}");
    let pr_base = gh.default_branch(&plan.repo);
    let mut warnings = plan.warnings.clone();
    if pr_base.is_none() {
        warnings.push(format!(
            "gh could not tell the default branch of {}, so the pr_create command uses {base}, the branch the new branch was made from; check that --base is the branch you want",
            plan.repo
        ));
    }
    let pr_base = pr_base.unwrap_or_else(|| base.clone());
    let sha = commit_files(env, root, &base, &plan.add, &subject).map_err(|e| vec![e])?;
    doc.push(("committed", Value::Bool(true)));
    doc.push(("branch", text(BRANCH)));
    doc.push(("commit", text(&sha)));
    doc.push((
        "files",
        obj(vec![
            ("added", path_list(plan.add.iter().copied())),
            ("unchanged", unchanged),
            ("skipped", skipped),
        ]),
    ));
    doc.push(("workflows", workflow_names(args)));
    doc.push(("warnings", list(&warnings)));
    doc.push(("push", text(&format!("git push -u origin {BRANCH}"))));
    let body = format!("Adds the {what}. Made by anthology board github apply.");
    doc.push((
        "pr_create",
        text(&format!(
            "gh pr create --repo {} --base {} --head {BRANCH} --title {} --body {}",
            plan.repo,
            quote(&pr_base),
            quote(&subject),
            quote(&body)
        )),
    ));
    Ok(obj(doc))
}

/// Branch, write, commit; on any failure the branch and the files are taken back out.
fn commit_files(
    env: &Env,
    root: &Path,
    base: &str,
    files: &[&Asset],
    subject: &str,
) -> Result<String, String> {
    git_ok(env, root, &["checkout", "-q", "-b", BRANCH])?;
    let mut written: Vec<PathBuf> = Vec::new();
    let result = write_all(env, root, files, &mut written)
        .and_then(|()| git_ok(env, root, &["commit", "-q", "-m", subject]))
        .and_then(|_| git_ok(env, root, &["rev-parse", "HEAD"]));
    if result.is_err() {
        let _ = git_run(env, root, &["reset", "-q"]);
        for path in &written {
            let _ = fs::remove_file(path);
        }
        let _ = git_run(env, root, &["checkout", "-q", base]);
        let _ = git_run(env, root, &["branch", "-q", "-D", BRANCH]);
    }
    result
}

fn write_all(
    env: &Env,
    root: &Path,
    files: &[&Asset],
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for file in files {
        let path = root.join(&file.path);
        let io = |e: std::io::Error| format!("cannot write {}: {e}", file.path);
        fs::create_dir_all(path.parent().unwrap_or(root)).map_err(io)?;
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(io)?;
        written.push(path.clone());
        out.write_all(&file.bytes).map_err(io)?;
        let mode = if file.exec { 0o755 } else { 0o644 };
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).map_err(io)?;
    }
    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let mut add = vec!["add", "--"];
    add.extend(paths);
    git_ok(env, root, &add).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anthology_pycompat::json::{self, Value};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::Command;

    const LABELS: &str = r##"[
  {"name": "needs:owner-decision", "color": "D93F0B", "description": "A choice only the owner can make"},
  {"name": "state:in-progress", "color": "#FBCA04", "description": "Work has started"},
  {"name": "bug", "color": "d73a4a", "description": "Something is broken"}
]
"##;

    /// A `gh` that logs its arguments and answers from files in `fake/`.
    const FAKE_GH: &str = r#"#!/bin/sh
d=$(dirname "$0")/../fake
echo "$*" >> "$d/log"
case "$1 $2" in
"auth status")
    echo "Logged in with token ghp_SECRET123" >&2
    exit "$(cat "$d/auth")"
    ;;
"repo view")
    case "$*" in
    *defaultBranchRef*) cat "$d/default" ;;
    *) cat "$d/repo" ;;
    esac
    ;;
"label list") cat "$d/labels" ;;
"label create")
    if [ "$3" = "$(cat "$d/create_fail" 2>/dev/null)" ]; then
        cat "$d/create_msg" >&2
        exit 1
    fi
    ;;
*)
    echo "unexpected: $*" >&2
    exit 9
    ;;
esac
"#;

    fn git_in(dir: &Path, home: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("HOME", home)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "T")
            .env("GIT_AUTHOR_EMAIL", "t@example.com")
            .env("GIT_COMMITTER_NAME", "T")
            .env("GIT_COMMITTER_EMAIL", "t@example.com")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("utf-8")
            .trim()
            .to_string()
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, text).expect("write");
    }

    fn strings(v: &Value) -> Vec<String> {
        v.as_array()
            .expect("array")
            .iter()
            .map(|s| s.as_str().expect("string").to_string())
            .collect()
    }

    fn get<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
        path.iter().fold(v, |v, k| {
            v.as_object()
                .and_then(|m| m.get(k))
                .unwrap_or_else(|| panic!("no {k} in {path:?}"))
        })
    }

    /// A git repo on `main` with one commit, a fake `gh`, and a plugin folder with the assets.
    struct Case {
        dir: tempfile::TempDir,
        env: Env,
    }

    impl Case {
        fn new() -> Case {
            let dir = tempfile::tempdir().expect("tmp");
            let root = dir.path();
            let (home, repo, bin, fake, plugin) = (
                root.join("home"),
                root.join("repo"),
                root.join("bin"),
                root.join("fake"),
                root.join("plugin"),
            );
            fs::create_dir_all(&home).expect("home");
            fs::create_dir_all(&repo).expect("repo");
            fs::create_dir_all(&bin).expect("bin");
            fs::create_dir_all(&fake).expect("fake");
            git_in(&repo, &home, &["init", "-q", "-b", "main"]);
            write(&repo.join("README.md"), "hello\n");
            git_in(&repo, &home, &["add", "."]);
            git_in(&repo, &home, &["commit", "-q", "-m", "init"]);
            write(&bin.join("gh"), FAKE_GH);
            fs::set_permissions(bin.join("gh"), fs::Permissions::from_mode(0o755)).expect("chmod");
            write(&fake.join("auth"), "0");
            write(&fake.join("repo"), r#"{"nameWithOwner":"acme/widgets"}"#);
            write(&fake.join("labels"), "[]");
            write(
                &fake.join("default"),
                r#"{"defaultBranchRef":{"name":"main"}}"#,
            );
            let assets = plugin.join("board/github");
            write(&assets.join("labels.json"), LABELS);
            write(&assets.join("pull_request_template.md"), "## Summary\n");
            for name in ["bug", "request", "question"] {
                write(
                    &assets.join(format!("ISSUE_TEMPLATE/{name}.md")),
                    &format!("{name}\n"),
                );
            }
            for name in ["labels", "server-command", "release", "reminders"] {
                write(
                    &assets.join(format!("workflows/{name}.yml")),
                    &format!("name: {name}\n"),
                );
            }
            for name in ["parse-body.sh", "comment.sh"] {
                write(&assets.join(format!("scripts/{name}")), "#!/bin/sh\n");
            }
            let path = format!(
                "{}:{}",
                bin.display(),
                std::env::var("PATH").unwrap_or_default()
            );
            let env = Env::default()
                .with("PATH", &path)
                .with_os("HOME", &home)
                .with_os("CLAUDE_PLUGIN_ROOT", &plugin)
                .with("GIT_CONFIG_NOSYSTEM", "1")
                .with("GIT_AUTHOR_NAME", "T")
                .with("GIT_AUTHOR_EMAIL", "t@example.com")
                .with("GIT_COMMITTER_NAME", "T")
                .with("GIT_COMMITTER_EMAIL", "t@example.com");
            Case { dir, env }
        }

        fn repo(&self) -> PathBuf {
            self.dir.path().join("repo")
        }

        fn fake(&self, name: &str, text: &str) {
            write(&self.dir.path().join("fake").join(name), text);
        }

        fn git(&self, args: &[&str]) -> String {
            git_in(&self.repo(), &self.dir.path().join("home"), args)
        }

        fn log(&self) -> String {
            fs::read_to_string(self.dir.path().join("fake/log")).unwrap_or_default()
        }

        /// The `gh label create` calls, as logged.
        fn creates(&self) -> Vec<String> {
            self.log()
                .lines()
                .filter(|l| l.starts_with("label create"))
                .map(str::to_string)
                .collect()
        }

        fn run_in(&self, env: &Env, args: &[&str]) -> (i32, Value) {
            let args: Vec<OsString> = args.iter().map(OsString::from).collect();
            let out = run_with(&args, env, Some(self.repo()), None);
            let text = String::from_utf8(out.stdout).expect("utf-8");
            let doc = json::loads(&text).unwrap_or_else(|e| panic!("not JSON ({e:?}): {text}"));
            (out.code, doc)
        }

        fn run(&self, args: &[&str]) -> (i32, Value) {
            self.run_in(&self.env, args)
        }

        fn errors(doc: &Value) -> String {
            strings(get(doc, &["errors"])).join("\n")
        }
    }

    const MESSAGE: &str = "chore: add the Anthology board labels and templates";
    const MESSAGE_LABELS_ONLY: &str = "chore: add the Anthology board label list";
    const MESSAGE_ALL: &str = "chore: add the Anthology board labels, templates and workflows";

    /// The hint's `--title` must be the commit subject, quoted for a shell.
    fn assert_pr_title(doc: &Value, subject: &str) {
        let pr = get(doc, &["pr_create"]).as_str().expect("pr");
        assert!(pr.contains(&format!(" --title '{subject}' ")), "{pr}");
    }

    #[test]
    fn preview_lists_what_it_would_do_and_changes_nothing() {
        let c = Case::new();
        c.fake("labels", r#"[{"name": "Bug"}, {"name": "enhancement"}]"#);
        let (code, doc) = c.run(&["github", "preview"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(get(&doc, &["ok"]).as_bool(), Some(true));
        assert_eq!(get(&doc, &["repo"]).as_str(), Some("acme/widgets"));
        let create: Vec<String> = get(&doc, &["labels", "create"])
            .as_array()
            .expect("array")
            .iter()
            .map(|l| get(l, &["name"]).as_str().expect("name").to_string())
            .collect();
        assert_eq!(create, ["needs:owner-decision", "state:in-progress"]);
        assert_eq!(strings(get(&doc, &["labels", "kept"])), ["bug"]);
        let add = strings(get(&doc, &["files", "add"]));
        for want in [
            ".github/anthology-labels.json",
            ".github/pull_request_template.md",
            ".github/ISSUE_TEMPLATE/bug.md",
            ".github/ISSUE_TEMPLATE/request.md",
            ".github/ISSUE_TEMPLATE/question.md",
        ] {
            assert!(add.contains(&want.to_string()), "{want} not in {add:?}");
        }
        assert_eq!(add.len(), 5, "{add:?}");
        assert!(c.creates().is_empty(), "{}", c.log());
        assert!(c.log().contains("label list --json name --limit 200"));
        assert_eq!(c.git(&["status", "--porcelain"]), "");
        assert_eq!(c.git(&["branch", "--list", "chore/anthology-board"]), "");
    }

    #[test]
    fn apply_on_a_clean_repo_makes_labels_one_branch_and_one_commit() {
        let c = Case::new();
        let main_before = c.git(&["rev-parse", "main"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(get(&doc, &["ok"]).as_bool(), Some(true));
        let creates = c.creates();
        assert_eq!(
            creates,
            [
                "label create needs:owner-decision --color D93F0B --description A choice only the owner can make --repo acme/widgets",
                "label create state:in-progress --color FBCA04 --description Work has started --repo acme/widgets",
                "label create bug --color d73a4a --description Something is broken --repo acme/widgets",
            ]
        );
        assert!(!c.log().contains("--force"));
        assert_eq!(
            c.git(&["branch", "--show-current"]),
            "chore/anthology-board"
        );
        assert_eq!(c.git(&["log", "-1", "--format=%s"]), MESSAGE);
        assert_eq!(c.git(&["rev-parse", "main"]), main_before);
        assert_eq!(c.git(&["status", "--porcelain"]), "");
        let committed = c.git(&["show", "--name-only", "--format="]);
        assert!(
            committed.contains(".github/anthology-labels.json"),
            "{committed}"
        );
        assert!(
            committed.contains(".github/pull_request_template.md"),
            "{committed}"
        );
        assert_eq!(
            fs::read_to_string(c.repo().join(".github/anthology-labels.json")).expect("labels"),
            LABELS
        );
        assert_eq!(
            get(&doc, &["push"]).as_str(),
            Some("git push -u origin chore/anthology-board")
        );
        let pr = get(&doc, &["pr_create"]).as_str().expect("pr");
        assert!(
            pr.starts_with(
                "gh pr create --repo acme/widgets --base main --head chore/anthology-board "
            ),
            "{pr}"
        );
        assert_pr_title(&doc, MESSAGE);
        assert!(!c.log().contains("push"));
    }

    #[test]
    fn labels_only_names_the_label_list_in_the_commit_and_the_pr_title() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply", "--no-templates"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(c.git(&["log", "-1", "--format=%s"]), MESSAGE_LABELS_ONLY);
        assert_pr_title(&doc, MESSAGE_LABELS_ONLY);
    }

    #[test]
    fn labels_and_templates_name_both() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(c.git(&["log", "-1", "--format=%s"]), MESSAGE);
        assert_pr_title(&doc, MESSAGE);
    }

    #[test]
    fn labels_templates_and_workflows_name_all_three() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply", "--workflow", "release"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(c.git(&["log", "-1", "--format=%s"]), MESSAGE_ALL);
        assert_pr_title(&doc, MESSAGE_ALL);
    }

    #[test]
    fn the_subject_names_only_the_kinds_that_were_written() {
        let c = Case::new();
        write(&c.repo().join(".github/anthology-labels.json"), LABELS);
        c.git(&["add", "."]);
        c.git(&["commit", "-q", "-m", "labels file"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        let want = "chore: add the Anthology board templates";
        assert_eq!(c.git(&["log", "-1", "--format=%s"]), want);
        assert_pr_title(&doc, want);
    }

    #[test]
    fn the_pr_base_is_the_default_branch_not_the_branch_apply_ran_on() {
        let c = Case::new();
        c.git(&["checkout", "-q", "-b", "ops/board-labels-run"]);
        c.fake("default", r#"{"defaultBranchRef":{"name":"trunk"}}"#);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        let pr = get(&doc, &["pr_create"]).as_str().expect("pr");
        assert!(
            pr.starts_with(
                "gh pr create --repo acme/widgets --base trunk --head chore/anthology-board "
            ),
            "{pr}"
        );
        assert!(!pr.contains("ops/board-labels-run"), "{pr}");
        assert!(
            c.log()
                .contains("repo view acme/widgets --json defaultBranchRef"),
            "{}",
            c.log()
        );
        assert!(strings(get(&doc, &["warnings"])).is_empty(), "{doc:?}");
    }

    #[test]
    fn an_unreadable_default_branch_falls_back_to_the_start_branch_with_a_warning() {
        let c = Case::new();
        c.git(&["checkout", "-q", "-b", "ops/board-labels-run"]);
        fs::remove_file(c.dir.path().join("fake/default")).expect("rm");
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        let pr = get(&doc, &["pr_create"]).as_str().expect("pr");
        assert!(pr.contains(" --base ops/board-labels-run "), "{pr}");
        let warnings = strings(get(&doc, &["warnings"])).join("\n");
        assert!(warnings.contains("default branch"), "{warnings}");
    }

    #[test]
    fn apply_keeps_labels_that_exist() {
        let c = Case::new();
        c.fake("labels", r#"[{"name": "bug"}]"#);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(c.creates().len(), 2);
        assert_eq!(strings(get(&doc, &["labels", "kept"])), ["bug"]);
        assert_eq!(strings(get(&doc, &["labels", "created"])).len(), 2);
    }

    #[test]
    fn a_label_that_appears_between_the_list_and_the_create_is_kept() {
        let c = Case::new();
        c.fake("create_fail", "bug");
        c.fake(
            "create_msg",
            "label with name \"bug\" already exists; use `--force` to update",
        );
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(strings(get(&doc, &["labels", "kept"])), ["bug"]);
    }

    #[test]
    fn a_label_that_fails_to_create_stops_before_any_branch() {
        let c = Case::new();
        c.fake("create_fail", "state:in-progress");
        c.fake("create_msg", "HTTP 403: forbidden");
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("state:in-progress"), "{doc:?}");
        assert_eq!(c.git(&["branch", "--list", "chore/anthology-board"]), "");
        assert_eq!(c.git(&["status", "--porcelain"]), "");
    }

    #[test]
    fn a_dirty_tree_is_a_blocker_in_preview_and_a_refusal_in_apply() {
        let c = Case::new();
        write(&c.repo().join("notes.txt"), "mine\n");
        let (code, doc) = c.run(&["github", "preview"]);
        assert_eq!(code, 0, "{doc:?}");
        assert!(strings(get(&doc, &["blockers"]))[0].contains("uncommitted"));
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("uncommitted"), "{doc:?}");
        assert!(
            c.creates().is_empty(),
            "nothing is created before a refusal"
        );
        assert_eq!(c.git(&["branch", "--list", "chore/anthology-board"]), "");
        assert!(c.repo().join("notes.txt").exists());
    }

    #[test]
    fn a_detached_head_is_refused() {
        let c = Case::new();
        c.git(&["checkout", "-q", "--detach"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("detached"), "{doc:?}");
        assert!(c.creates().is_empty());
    }

    #[test]
    fn an_existing_branch_is_refused() {
        let c = Case::new();
        c.git(&["branch", "chore/anthology-board"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(
            Case::errors(&doc).contains("chore/anthology-board"),
            "{doc:?}"
        );
        assert!(c.creates().is_empty());
    }

    #[test]
    fn a_failed_commit_leaves_the_default_branch_and_the_tree_as_they_were() {
        let c = Case::new();
        let hook = c.repo().join(".git/hooks/pre-commit");
        write(&hook, "#!/bin/sh\nexit 1\n");
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("chmod");
        let main_before = c.git(&["rev-parse", "main"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 1, "{doc:?}");
        assert_eq!(c.git(&["branch", "--show-current"]), "main");
        assert_eq!(c.git(&["rev-parse", "main"]), main_before);
        assert_eq!(c.git(&["branch", "--list", "chore/anthology-board"]), "");
        assert_eq!(c.git(&["status", "--porcelain"]), "");
    }

    #[test]
    fn a_file_that_exists_and_differs_is_skipped_and_one_that_matches_is_left() {
        let c = Case::new();
        write(&c.repo().join(".github/pull_request_template.md"), "mine\n");
        write(&c.repo().join(".github/ISSUE_TEMPLATE/bug.md"), "bug\n");
        c.git(&["add", "."]);
        c.git(&["commit", "-q", "-m", "templates"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        let skipped: Vec<String> = get(&doc, &["files", "skipped"])
            .as_array()
            .expect("array")
            .iter()
            .map(|s| get(s, &["path"]).as_str().expect("path").to_string())
            .collect();
        assert_eq!(skipped, [".github/pull_request_template.md"]);
        assert_eq!(
            strings(get(&doc, &["files", "unchanged"])),
            [".github/ISSUE_TEMPLATE/bug.md"]
        );
        assert_eq!(
            fs::read_to_string(c.repo().join(".github/pull_request_template.md")).expect("read"),
            "mine\n"
        );
        let added = strings(get(&doc, &["files", "added"]));
        assert!(!added.contains(&".github/pull_request_template.md".to_string()));
        assert!(added.contains(&".github/ISSUE_TEMPLATE/request.md".to_string()));
        let committed = c.git(&["show", "--name-only", "--format="]);
        assert!(!committed.contains("pull_request_template"), "{committed}");
    }

    #[test]
    fn a_link_in_the_way_is_skipped_and_never_followed() {
        let c = Case::new();
        let elsewhere = c.dir.path().join("elsewhere");
        fs::create_dir_all(&elsewhere).expect("mkdir");
        fs::create_dir_all(c.repo().join(".github")).expect("mkdir");
        std::os::unix::fs::symlink(&elsewhere, c.repo().join(".github/ISSUE_TEMPLATE"))
            .expect("link");
        c.git(&["add", "."]);
        c.git(&["commit", "-q", "-m", "link"]);
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert_eq!(fs::read_dir(&elsewhere).expect("dir").count(), 0);
        assert_eq!(
            get(&doc, &["files", "skipped"])
                .as_array()
                .expect("array")
                .len(),
            3
        );
    }

    #[test]
    fn no_workflow_is_added_unless_asked_for() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply"]);
        assert_eq!(code, 0, "{doc:?}");
        assert!(!c.repo().join(".github/workflows").exists());
        assert!(!c.repo().join(".github/anthology").exists());
    }

    #[test]
    fn each_chosen_workflow_comes_with_the_scripts() {
        let c = Case::new();
        let (code, doc) = c.run(&[
            "github",
            "apply",
            "--workflow",
            "release",
            "--workflow",
            "labels",
        ]);
        assert_eq!(code, 0, "{doc:?}");
        let flows = c.repo().join(".github/workflows");
        assert!(flows.join("anthology-board-labels.yml").is_file());
        assert!(flows.join("anthology-board-release.yml").is_file());
        assert!(!flows.join("anthology-board-reminders.yml").exists());
        assert!(!flows.join("anthology-board-server-command.yml").exists());
        let script = c.repo().join(".github/anthology/scripts/parse-body.sh");
        assert!(script.is_file());
        assert_eq!(
            fs::metadata(&script).expect("meta").permissions().mode() & 0o111,
            0o111
        );
        assert_eq!(strings(get(&doc, &["workflows"])), ["labels", "release"]);
    }

    #[test]
    fn preview_names_the_workflow_files() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "preview", "--workflow", "reminders"]);
        assert_eq!(code, 0, "{doc:?}");
        let add = strings(get(&doc, &["files", "add"]));
        assert!(add.contains(&".github/workflows/anthology-board-reminders.yml".to_string()));
        assert!(add.contains(&".github/anthology/scripts/comment.sh".to_string()));
        assert!(!c.repo().join(".github").exists());
    }

    #[test]
    fn an_unknown_workflow_is_refused() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "preview", "--workflow", "deploy"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("deploy"), "{doc:?}");
    }

    #[test]
    fn no_templates_keeps_only_the_labels_file() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply", "--no-templates"]);
        assert_eq!(code, 0, "{doc:?}");
        assert!(c.repo().join(".github/anthology-labels.json").is_file());
        assert!(!c.repo().join(".github/pull_request_template.md").exists());
        assert!(!c.repo().join(".github/ISSUE_TEMPLATE").exists());
    }

    #[test]
    fn repo_flag_replaces_the_detection() {
        let c = Case::new();
        let (code, doc) = c.run(&["github", "apply", "--repo", "other/thing"]);
        assert_eq!(code, 0, "{doc:?}");
        assert!(!c.log().contains("nameWithOwner"), "{}", c.log());
        assert!(
            c.creates()
                .iter()
                .all(|l| l.ends_with("--repo other/thing"))
        );
        assert_eq!(get(&doc, &["repo"]).as_str(), Some("other/thing"));
        let (code, doc) = c.run(&["github", "preview", "--repo", "not a repo"]);
        assert_eq!(code, 1, "{doc:?}");
    }

    #[test]
    fn a_missing_gh_is_refused_with_the_fix() {
        let c = Case::new();
        let git = anthology_core::git::resolve_git(&Env::from_process()).expect("git");
        let only_git = c.dir.path().join("only-git");
        fs::create_dir_all(&only_git).expect("mkdir");
        std::os::unix::fs::symlink(git, only_git.join("git")).expect("link");
        let env = c.env.clone().with_os("PATH", &only_git);
        for mode in ["preview", "apply"] {
            let (code, doc) = c.run_in(&env, &["github", mode]);
            assert_eq!(code, 1, "{doc:?}");
            let errors = Case::errors(&doc);
            assert!(
                errors.contains("gh") && errors.contains("not installed"),
                "{errors}"
            );
            assert!(errors.contains("install"), "{errors}");
        }
        assert_eq!(c.git(&["branch", "--list", "chore/anthology-board"]), "");
    }

    #[test]
    fn a_gh_that_is_not_signed_in_is_refused_and_no_token_is_printed() {
        let c = Case::new();
        c.fake("auth", "1");
        for mode in ["preview", "apply"] {
            let args: Vec<OsString> = ["github", mode].iter().map(OsString::from).collect();
            let out = run_with(&args, &c.env, Some(c.repo()), None);
            let text = String::from_utf8(out.stdout).expect("utf-8");
            assert_eq!(out.code, 1, "{text}");
            assert!(text.contains("gh auth login"), "{text}");
            assert!(!text.contains("ghp_SECRET123"), "{text}");
            assert!(!String::from_utf8_lossy(&out.stderr).contains("ghp_SECRET123"));
        }
        assert!(c.creates().is_empty());
    }

    #[test]
    fn a_folder_that_is_not_a_repo_is_refused() {
        let c = Case::new();
        let bare = c.dir.path().join("plain");
        fs::create_dir_all(&bare).expect("mkdir");
        let (code, doc) = c.run(&["github", "preview", "--cwd", bare.to_str().expect("utf-8")]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("git repository"), "{doc:?}");
    }

    #[test]
    fn missing_assets_are_refused_by_name() {
        let c = Case::new();
        let plugin = c.dir.path().join("plugin/board/github");
        fs::remove_file(plugin.join("labels.json")).expect("rm");
        let (code, doc) = c.run(&["github", "preview"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("labels.json"), "{doc:?}");
        let c = Case::new();
        fs::remove_file(
            c.dir
                .path()
                .join("plugin/board/github/workflows/release.yml"),
        )
        .expect("rm");
        let (code, doc) = c.run(&["github", "preview", "--workflow", "release"]);
        assert_eq!(code, 1, "{doc:?}");
        assert!(Case::errors(&doc).contains("release"), "{doc:?}");
        let env = c
            .env
            .clone()
            .with("CLAUDE_PLUGIN_ROOT", "/nonexistent-anthology-plugin");
        let (code, doc) = c.run_in(&env, &["github", "preview"]);
        assert_eq!(code, 1, "{doc:?}");
    }

    #[test]
    fn a_bad_label_file_is_refused() {
        for bad in [
            r#"[{"name": "-x", "color": "D93F0B"}]"#,
            r#"[{"name": "x", "color": "red"}]"#,
            r#"[{"name": "x", "color": "D93F0B"}, {"name": "X", "color": "D93F0B"}]"#,
            r#"{"nope": []}"#,
            "not json",
        ] {
            let c = Case::new();
            write(&c.dir.path().join("plugin/board/github/labels.json"), bad);
            let (code, doc) = c.run(&["github", "preview"]);
            assert_eq!(code, 1, "{bad}: {doc:?}");
        }
    }

    #[test]
    fn the_plugin_root_flag_wins_over_the_environment() {
        let c = Case::new();
        let env = c
            .env
            .clone()
            .with("CLAUDE_PLUGIN_ROOT", "/nonexistent-anthology-plugin");
        let plugin = c.dir.path().join("plugin");
        let (code, doc) = c.run_in(
            &env,
            &[
                "github",
                "preview",
                "--plugin-root",
                plugin.to_str().expect("utf-8"),
            ],
        );
        assert_eq!(code, 0, "{doc:?}");
    }

    #[test]
    fn bad_arguments_are_a_refusal_with_exit_1() {
        let c = Case::new();
        for args in [
            &[][..],
            &["github"],
            &["nope", "preview"],
            &["github", "publish"],
            &["github", "preview", "--surprise"],
            &["github", "preview", "--cwd"],
            &["github", "preview", "--repo", "a/b", "--repo", "c/d"],
            &["github", "preview", "--workflow"],
        ] {
            let (code, doc) = c.run(args);
            assert_eq!(code, 1, "{args:?}: {doc:?}");
            assert_eq!(get(&doc, &["ok"]).as_bool(), Some(false), "{args:?}");
        }
    }
}
