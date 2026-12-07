//! One inbox item as a Markdown file: its types, how a file is read and how one is written.
//!
//! The layout is a contract the VS Code extension codes against (`docs/inbox.md`):
//!
//! ```text
//! ---
//! id: 12
//! kind: question        (question | task | blocker)
//! status: open          (open | answered | closed)
//! created: 2026-12-07T10:00:00Z
//! recommended: 2        (questions only)
//! seen: false
//! needed: decision      (blockers only: access | fix | decision | skip)
//! ---
//! # Title
//! Detail text.
//!
//! ## Options            (questions: a numbered list)
//! ## Command            (tasks: one fenced block)
//! ## Answer             (written by `answer`; last; `key: value` lines)
//! ```
//!
//! Reading is forgiving (a `# comment` after a front matter value, CRLF, a missing `seen`); writing
//! is exact. Two things are this crate's own: a `text:` answer may run over several lines, each
//! after the first indented by two spaces, and a line of text that spells a section heading gets a
//! space in front so it cannot open one.

use anthology_core::clock::utc_date;

/// The longest title, in characters.
pub const MAX_TITLE: usize = 200;
/// The longest detail, command or answer text, in characters.
pub const MAX_TEXT: usize = 8000;
/// The longest option, in characters.
pub const MAX_OPTION: usize = 300;

const HEADINGS: [&str; 3] = ["## Options", "## Command", "## Answer"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Question,
    Task,
    Blocker,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Question => "question",
            Kind::Task => "task",
            Kind::Blocker => "blocker",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "question" => Some(Kind::Question),
            "task" => Some(Kind::Task),
            "blocker" => Some(Kind::Blocker),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open,
    Answered,
    Closed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Open => "open",
            Status::Answered => "answered",
            Status::Closed => "closed",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        match s {
            "open" => Some(Status::Open),
            "answered" => Some(Status::Answered),
            "closed" => Some(Status::Closed),
            _ => None,
        }
    }
}

/// What a blocker needs from the owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needed {
    Access,
    Fix,
    Decision,
    Skip,
}

impl Needed {
    pub fn as_str(self) -> &'static str {
        match self {
            Needed::Access => "access",
            Needed::Fix => "fix",
            Needed::Decision => "decision",
            Needed::Skip => "skip",
        }
    }

    pub fn parse(s: &str) -> Option<Needed> {
        match s {
            "access" => Some(Needed::Access),
            "fix" => Some(Needed::Fix),
            "decision" => Some(Needed::Decision),
            "skip" => Some(Needed::Skip),
            _ => None,
        }
    }
}

/// The `## Answer` block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// A question's option number, `other`, or a blocker's `access-granted` or `skip`.
    pub choice: Option<String>,
    pub text: Option<String>,
    /// A task's outcome.
    pub done: Option<bool>,
    pub answered: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u32,
    pub kind: Kind,
    pub status: Status,
    pub created: String,
    pub recommended: Option<u32>,
    pub seen: bool,
    pub needed: Option<Needed>,
    pub title: String,
    pub detail: String,
    pub options: Vec<String>,
    pub command: Option<String>,
    pub answer: Option<Answer>,
}

/// `YYYY-MM-DDTHH:MM:SSZ` for an epoch second.
pub fn iso(now: i64) -> String {
    let d = utc_date(now);
    let s = now.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        d.iso(),
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

/// The file-name part of a title: lowercase ASCII words joined by dashes, at most 40 characters.
pub fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut s = words.join("-");
    s.truncate(40);
    let s = s.trim_end_matches('-');
    if s.is_empty() {
        "item".into()
    } else {
        s.into()
    }
}

/// One line: control characters and runs of white space become one space.
pub fn one_line(s: &str) -> String {
    let spaced: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Several lines: `\n` line ends, no control characters but the tab, trimmed.
pub fn multi_line(s: &str) -> String {
    let unified = s.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = unified
        .chars()
        .map(|c| {
            if c.is_control() && c != '\n' && c != '\t' {
                ' '
            } else {
                c
            }
        })
        .collect();
    kept.trim_matches('\n').trim_end().to_string()
}

/// `text` with a space before each line that spells a section heading.
fn defang(text: &str) -> String {
    text.lines()
        .map(|l| {
            if HEADINGS.contains(&l.trim_end()) {
                format!(" {l}")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The fence for a block of text: three backticks, or one more than its longest run of them.
fn fence_for(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

/// The `## Answer` block, ending in a newline.
pub fn render_answer(a: &Answer) -> String {
    let mut out = String::from("## Answer\n");
    if let Some(choice) = &a.choice {
        out.push_str(&format!("choice: {choice}\n"));
    }
    if let Some(text) = &a.text {
        let mut lines = text.lines();
        out.push_str(&format!("text: {}\n", lines.next().unwrap_or("")));
        for line in lines {
            out.push_str(&format!("  {line}\n"));
        }
    }
    if let Some(done) = a.done {
        out.push_str(&format!("done: {done}\n"));
    }
    out.push_str(&format!("answered: {}\n", a.answered));
    out
}

impl Item {
    /// The whole file text.
    pub fn render(&self) -> String {
        let mut out = format!(
            "---\nid: {}\nkind: {}\nstatus: {}\ncreated: {}\n",
            self.id,
            self.kind.as_str(),
            self.status.as_str(),
            self.created
        );
        if let Some(n) = self.recommended {
            out.push_str(&format!("recommended: {n}\n"));
        }
        out.push_str(&format!("seen: {}\n", self.seen));
        if let Some(needed) = self.needed {
            out.push_str(&format!("needed: {}\n", needed.as_str()));
        }
        out.push_str(&format!("---\n# {}\n", self.title));
        if !self.detail.is_empty() {
            out.push_str(&defang(&self.detail));
            out.push('\n');
        }
        if !self.options.is_empty() {
            out.push_str("\n## Options\n");
            for (n, option) in self.options.iter().enumerate() {
                out.push_str(&format!("{}. {option}\n", n + 1));
            }
        }
        if let Some(command) = &self.command {
            let command = defang(command);
            let fence = fence_for(&command);
            out.push_str(&format!("\n## Command\n{fence}\n{command}\n{fence}\n"));
        }
        if let Some(answer) = &self.answer {
            out.push('\n');
            out.push_str(&render_answer(answer));
        }
        out
    }

    /// Reads a file's text. `name_id` is the number in the file name: it fills a missing `id`, and
    /// a front matter `id` that differs is an error.
    pub fn parse(text: &str, name_id: Option<u32>) -> Result<Item, String> {
        let text = text
            .strip_prefix('\u{feff}')
            .unwrap_or(text)
            .replace("\r\n", "\n");
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some("---") {
            return Err("no front matter".into());
        }
        let mut front: Vec<(&str, &str)> = Vec::new();
        let mut closed = false;
        for line in lines.by_ref() {
            if line.trim_end() == "---" {
                closed = true;
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let v = v.split(" #").next().unwrap_or("").trim();
                front.push((k.trim(), v));
            }
        }
        if !closed {
            return Err("front matter is not closed".into());
        }
        let field = |name: &str| front.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
        let number = |name: &str| -> Result<Option<u32>, String> {
            field(name)
                .map(|v| {
                    v.parse::<u32>()
                        .map_err(|_| format!("{name} is not a number"))
                })
                .transpose()
        };
        let kind = field("kind")
            .and_then(Kind::parse)
            .ok_or("kind is missing or unknown")?;
        let status = field("status")
            .and_then(Status::parse)
            .ok_or("status is missing or unknown")?;
        let id = match (number("id")?, name_id) {
            (Some(a), Some(b)) if a != b => return Err("id does not match the file name".into()),
            (Some(a), _) | (None, Some(a)) => a,
            (None, None) => return Err("no id".into()),
        };
        let needed = match field("needed") {
            None | Some("") => None,
            Some(v) => Some(Needed::parse(v).ok_or("needed is unknown")?),
        };
        let body: Vec<&str> = lines.collect();
        let first = body
            .iter()
            .position(|l| !l.trim().is_empty())
            .ok_or("no title")?;
        let title = body[first]
            .strip_prefix("# ")
            .map(one_line)
            .filter(|t| !t.is_empty())
            .ok_or("no title")?;
        let (mut detail, mut options, mut command, mut answer) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut section = 0;
        let mut has_answer = false;
        for line in &body[first + 1..] {
            match line.trim_end() {
                "## Options" => section = 1,
                "## Command" => section = 2,
                "## Answer" => {
                    section = 3;
                    has_answer = true;
                }
                _ => [&mut detail, &mut options, &mut command, &mut answer][section].push(*line),
            }
        }
        Ok(Item {
            id,
            kind,
            status,
            created: field("created").unwrap_or("").to_string(),
            recommended: number("recommended")?,
            seen: field("seen") == Some("true"),
            needed,
            title,
            detail: multi_line(&detail.join("\n")),
            options: options.iter().filter_map(|l| option_text(l)).collect(),
            command: command_text(&command),
            answer: has_answer.then(|| parse_answer(&answer)),
        })
    }
}

/// `3. text` gives `text`.
fn option_text(line: &str) -> Option<String> {
    let line = line.trim_start();
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = line[digits..].strip_prefix('.')?;
    (digits > 0 && rest.starts_with(' ')).then(|| rest.trim().to_string())
}

/// The text of a fenced block, or of the plain lines when there is no fence.
fn command_text(lines: &[&str]) -> Option<String> {
    let start = lines.iter().position(|l| !l.trim().is_empty())?;
    let open = lines[start].trim_end();
    let ticks = open.chars().take_while(|c| *c == '`').count();
    let text = if ticks >= 3 {
        let inner: Vec<&str> = lines[start + 1..]
            .iter()
            .take_while(|l| {
                let t = l.trim();
                !(t.len() >= ticks && t.chars().all(|c| c == '`'))
            })
            .copied()
            .collect();
        inner.join("\n")
    } else {
        lines[start..].join("\n")
    };
    let text = multi_line(&text);
    (!text.is_empty()).then_some(text)
}

fn parse_answer(lines: &[&str]) -> Answer {
    let mut a = Answer::default();
    let mut text: Option<Vec<String>> = None;
    let mut in_text = false;
    for line in lines {
        let key = ["choice", "text", "done", "answered"]
            .into_iter()
            .find(|k| line.strip_prefix(k).is_some_and(|r| r.starts_with(':')));
        let Some(key) = key else {
            if in_text {
                let cont = line
                    .strip_prefix("  ")
                    .unwrap_or(line.trim_start_matches(' '));
                text.get_or_insert_with(Vec::new)
                    .push(cont.trim_end().to_string());
            }
            continue;
        };
        let value = line[key.len() + 1..]
            .split(" #")
            .next()
            .unwrap_or("")
            .trim();
        in_text = key == "text";
        match key {
            "choice" => a.choice = Some(value.to_string()).filter(|v| !v.is_empty()),
            "text" => text = Some(vec![line[5..].trim().to_string()]),
            "done" => a.done = value.parse().ok(),
            _ => a.answered = value.to_string(),
        }
    }
    a.text = text
        .map(|t| multi_line(&t.join("\n")))
        .filter(|t| !t.is_empty());
    a
}

/// The line index of the closing `---` of the front matter, when the text has one.
fn front_end(lines: &[&str]) -> Option<usize> {
    if lines.first().map(|l| l.trim_end()) != Some("---") {
        return None;
    }
    (1..lines.len()).find(|&i| lines[i].trim_end() == "---")
}

fn join(lines: &[String]) -> String {
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// `text` with front matter field `key` set to `value`: the line is replaced, or added at the end
/// of the front matter. Nothing else changes.
pub fn set_front(text: &str, key: &str, value: &str) -> Option<String> {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let end = front_end(&lines)?;
    let mut out: Vec<String> = lines.iter().map(|l| (*l).to_string()).collect();
    let line = format!("{key}: {value}");
    match (1..end).find(|&i| {
        lines[i]
            .split_once(':')
            .is_some_and(|(k, _)| k.trim() == key)
    }) {
        Some(i) => out[i] = line,
        None => out.insert(end, line),
    }
    Some(join(&out))
}

/// `text` with its `## Answer` section (and anything after it) replaced by `answer`.
pub fn with_answer(text: &str, answer: &Answer) -> Option<String> {
    let text = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let end = front_end(&lines)?;
    let cut = (end + 1..lines.len())
        .find(|&i| lines[i].trim_end() == "## Answer")
        .unwrap_or(lines.len());
    let mut out: Vec<String> = lines[..cut].iter().map(|l| (*l).to_string()).collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    out.push(String::new());
    out.extend(render_answer(answer).lines().map(str::to_string));
    Some(join(&out))
}
