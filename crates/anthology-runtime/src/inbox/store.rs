//! The inbox folder: `<repo>/.anthology/inbox/NNNN-<slug>.md`, one file per item.
//!
//! On first use the folder is created with a `.gitignore` of `*`, so nothing in it is ever
//! committed. Every write goes to a temp file first: a new item is then linked into place (a
//! file that exists is never replaced, so two adds cannot share an id) and a changed one is
//! renamed over the old. Files are never deleted, so an id is not reused. A file that cannot be
//! read or parsed is skipped, and a link is not followed.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anthology_core::fsx;
use anthology_guard::mask::mask_secrets;

use super::item::{
    Answer, Item, Kind, MAX_OPTION, MAX_TEXT, MAX_TITLE, Needed, Status, iso, multi_line, one_line,
    set_front, slug, with_answer,
};

/// The inbox folder below the repo root.
pub const REL: &str = ".anthology/inbox";

/// The largest item file read; a bigger one counts as broken.
const MAX_FILE: u64 = 128 * 1024;

/// What `add` takes: the same fields as the command line.
#[derive(Clone, Debug, Default)]
pub struct NewItem {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
    pub options: Vec<String>,
    pub recommended: Option<u32>,
    pub command: Option<String>,
    pub needed: Option<Needed>,
}

/// How the owner answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A question's option number.
    Choice(u32),
    /// Free text: the Other box, or a blocker's pasted solution.
    Other(String),
    /// A task: done or not done.
    Done(bool),
    AccessGranted,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub pick: Pick,
    pub note: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Added {
    pub id: u32,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub item: Item,
    pub path: PathBuf,
}

/// Every readable item in id order, and how many files were skipped.
#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub items: Vec<Entry>,
    pub skipped: usize,
}

struct Loaded {
    path: PathBuf,
    text: String,
    item: Item,
}

pub struct Inbox {
    dir: PathBuf,
}

/// Refuses text that looks like a key or token.
fn refuse_secrets(parts: &[&str]) -> Result<(), String> {
    if mask_secrets(&parts.join("\n")).count > 0 {
        return Err("refused: the text looks like a key or token. Name the variable or file that holds it (for example GITHUB_TOKEN in a .env file) instead of pasting the value.".into());
    }
    Ok(())
}

fn too_long(what: &str, text: &str, max: usize) -> Result<(), String> {
    if text.chars().count() > max {
        return Err(format!("{what} is longer than {max} characters"));
    }
    Ok(())
}

impl NewItem {
    /// The item this describes (id 0), or why it is not allowed.
    fn build(&self, now: i64) -> Result<Item, String> {
        let title = one_line(&self.title);
        if title.is_empty() {
            return Err("the title is empty".into());
        }
        too_long("the title", &title, MAX_TITLE)?;
        let detail = multi_line(&self.detail);
        too_long("the detail", &detail, MAX_TEXT)?;
        let options: Vec<String> = self.options.iter().map(|o| one_line(o)).collect();
        for option in &options {
            if option.is_empty() {
                return Err("an option is empty".into());
            }
            too_long("an option", option, MAX_OPTION)?;
        }
        let command = self
            .command
            .as_deref()
            .map(multi_line)
            .filter(|c| !c.is_empty());
        if let Some(c) = &command {
            too_long("the command", c, MAX_TEXT)?;
        }
        let bad = |what: &str| {
            Err(format!(
                "{what} is not allowed for a {}",
                self.kind.as_str()
            ))
        };
        match self.kind {
            Kind::Question => {
                if !(2..=4).contains(&options.len()) {
                    return Err("a question needs 2 to 4 options (--option)".into());
                }
                if self
                    .recommended
                    .is_some_and(|n| n == 0 || n as usize > options.len())
                {
                    return Err("--recommended is not one of the options".into());
                }
                if command.is_some() {
                    return bad("--command");
                }
                if self.needed.is_some() {
                    return bad("--needed");
                }
            }
            Kind::Task | Kind::Blocker => {
                if !options.is_empty() {
                    return bad("--option");
                }
                if self.recommended.is_some() {
                    return bad("--recommended");
                }
                if self.kind == Kind::Blocker && command.is_some() {
                    return bad("--command");
                }
                if self.kind == Kind::Task && self.needed.is_some() {
                    return bad("--needed");
                }
            }
        }
        let mut secret_parts: Vec<&str> = vec![&title, &detail];
        secret_parts.extend(options.iter().map(String::as_str));
        secret_parts.extend(command.as_deref());
        refuse_secrets(&secret_parts)?;
        Ok(Item {
            id: 0,
            kind: self.kind,
            status: Status::Open,
            created: iso(now),
            recommended: self.recommended,
            seen: false,
            needed: (self.kind == Kind::Blocker).then(|| self.needed.unwrap_or(Needed::Decision)),
            title,
            detail,
            options,
            command,
            answer: None,
        })
    }
}

/// Creates `path` with `data` and fails with `AlreadyExists` when it exists. The data goes to a
/// temp file beside it first, then a hard link makes it appear whole and only if the name is free.
pub(super) fn write_new(path: &Path, data: &[u8]) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_file_name(format!(
        ".tmp-{}-{}.part",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let written = file.write_all(data).and_then(|()| file.flush());
    drop(file);
    let linked = written.and_then(|()| fs::hard_link(&tmp, path));
    let _ = fs::remove_file(&tmp);
    linked
}

impl Inbox {
    /// The inbox of the repo at `root`.
    pub fn at(root: &Path) -> Inbox {
        Inbox {
            dir: root.join(REL),
        }
    }

    pub fn exists(&self) -> bool {
        self.dir.is_dir()
    }

    fn ensure(&self) -> Result<(), String> {
        let fail = |e: io::Error| format!("cannot create {}: {e}", self.dir.display());
        fs::create_dir_all(&self.dir).map_err(fail)?;
        match write_new(&self.dir.join(".gitignore"), b"*\n") {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(fail(e)),
        }
    }

    /// `(id, file name)` of each file named like an item, in order.
    fn names(&self) -> Vec<(u32, String)> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<(u32, String)> = dir
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter_map(|name| {
                let stem = name.strip_suffix(".md")?;
                let (digits, _) = stem.split_once('-')?;
                let id = (digits.len() >= 4 && digits.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| digits.parse::<u32>().ok())
                    .flatten()?;
                Some((id, name))
            })
            .collect();
        names.sort();
        names
    }

    fn read(&self, id: u32, name: &str) -> Result<Loaded, String> {
        let path = self.dir.join(name);
        let bytes = fsx::read_regular(&path, Some(MAX_FILE + 1)).map_err(|e| e.py_str())?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_FILE {
            return Err("empty or too large".into());
        }
        let text = String::from_utf8(bytes).map_err(|_| "not UTF-8".to_string())?;
        let item = Item::parse(&text, Some(id))?;
        Ok(Loaded { path, text, item })
    }

    fn load(&self, id: u32) -> Result<Loaded, String> {
        let (_, name) = self
            .names()
            .into_iter()
            .find(|(i, _)| *i == id)
            .ok_or_else(|| format!("no inbox item {id}"))?;
        self.read(id, &name)
            .map_err(|e| format!("inbox item {id} cannot be read: {e}"))
    }

    /// Every readable item in id order.
    pub fn list(&self) -> Listing {
        let mut listing = Listing::default();
        for (id, name) in self.names() {
            match self.read(id, &name) {
                Ok(l) => listing.items.push(Entry {
                    item: l.item,
                    path: l.path,
                }),
                Err(_) => listing.skipped += 1,
            }
        }
        listing
    }

    /// Replaces the file with `text` once `text` reads back as an item.
    fn store(&self, loaded: &Loaded, text: String) -> Result<Item, String> {
        let item = Item::parse(&text, Some(loaded.item.id))?;
        fsx::atomic_write(&loaded.path, text.as_bytes(), 0o600, ".tmp-", ".part")
            .map_err(|e| format!("cannot write {}: {}", loaded.path.display(), e.py_str()))?;
        Ok(item)
    }

    /// Writes a new item with the next free id.
    pub fn add(&self, new: &NewItem, now: i64) -> Result<Added, String> {
        let template = new.build(now)?;
        self.ensure()?;
        for _ in 0..20 {
            let id = self.names().last().map_or(1, |(id, _)| id + 1);
            let item = Item {
                id,
                ..template.clone()
            };
            let name = format!("{id:04}-{}.md", slug(&item.title));
            let path = self.dir.join(&name);
            match write_new(&path, item.render().as_bytes()) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot write {}: {e}", path.display())),
            }
            // Another add may have taken the id under a different name: the smaller name keeps it.
            if self.names().iter().any(|(i, n)| *i == id && *n < name) {
                let _ = fs::remove_file(&path);
                continue;
            }
            return Ok(Added { id, path });
        }
        Err("could not find a free id".into())
    }

    /// Records the owner's answer; the item is then answered and not yet seen.
    pub fn answer(&self, id: u32, reply: &Reply, now: i64) -> Result<Item, String> {
        let loaded = self.load(id)?;
        let item = &loaded.item;
        if item.status == Status::Closed {
            return Err(format!("inbox item {id} is closed"));
        }
        let note = reply
            .note
            .as_deref()
            .map(multi_line)
            .filter(|n| !n.is_empty());
        let mut answer = Answer {
            answered: iso(now),
            text: note.clone(),
            ..Answer::default()
        };
        match (&reply.pick, item.kind) {
            (Pick::Choice(n), Kind::Question) => {
                if *n == 0 || *n as usize > item.options.len() {
                    return Err(format!(
                        "option {n} does not exist (1 to {})",
                        item.options.len()
                    ));
                }
                answer.choice = Some(n.to_string());
            }
            (Pick::Other(text), _) => {
                let text = multi_line(text);
                if text.is_empty() {
                    return Err("the text is empty".into());
                }
                answer.choice = Some("other".into());
                answer.text = Some(match note {
                    Some(note) => format!("{text}\n{note}"),
                    None => text,
                });
            }
            (Pick::Done(done), Kind::Task) => answer.done = Some(*done),
            (Pick::AccessGranted, Kind::Blocker) => answer.choice = Some("access-granted".into()),
            (Pick::Skip, Kind::Blocker) => answer.choice = Some("skip".into()),
            _ => {
                return Err(format!(
                    "a {} cannot be answered that way",
                    item.kind.as_str()
                ));
            }
        }
        if let Some(text) = &answer.text {
            too_long("the text", text, MAX_TEXT)?;
            refuse_secrets(&[text])?;
        }
        let text = set_front(&loaded.text, "status", Status::Answered.as_str())
            .and_then(|t| set_front(&t, "seen", "false"))
            .and_then(|t| with_answer(&t, &answer))
            .ok_or("the file has no front matter")?;
        self.store(&loaded, text)
    }

    /// Withdraws an item that no longer matters.
    pub fn close(&self, id: u32) -> Result<Item, String> {
        let loaded = self.load(id)?;
        if loaded.item.status == Status::Closed {
            return Ok(loaded.item);
        }
        let text = set_front(&loaded.text, "status", Status::Closed.as_str())
            .ok_or("the file has no front matter")?;
        self.store(&loaded, text)
    }

    /// Records that the lead was given the answer.
    pub fn seen(&self, id: u32) -> Result<Item, String> {
        let loaded = self.load(id)?;
        if loaded.item.seen {
            return Ok(loaded.item);
        }
        let text = set_front(&loaded.text, "seen", "true").ok_or("the file has no front matter")?;
        self.store(&loaded, text)
    }
}
