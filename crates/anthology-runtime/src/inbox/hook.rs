//! What the lead is told about its inbox: the owner's answers it has not seen, and (at session
//! start) how many items still wait. The text is short on purpose: it rides on every prompt.

use super::item::{Item, Kind, Status, one_line};
use super::store::Inbox;

/// The most answers given in one go; the rest come with the next prompt.
const MAX_ANSWERS: usize = 5;
/// The most characters in one answer line.
const MAX_LINE: usize = 600;

fn cut(line: String) -> String {
    if line.chars().count() <= MAX_LINE {
        return line;
    }
    let mut cut: String = line.chars().take(MAX_LINE - 1).collect();
    cut.push('…');
    cut
}

/// One line for an answered item.
fn answer_line(item: &Item) -> String {
    let what = match &item.answer {
        None => "answered".to_string(),
        Some(a) => {
            let text = a.text.as_deref().map(one_line);
            let is_other = a.choice.as_deref() == Some("other");
            let mut what = match (item.kind, a.choice.as_deref(), a.done) {
                (_, Some("other"), _) => format!("other \"{}\"", text.as_deref().unwrap_or("")),
                (_, Some("access-granted"), _) => "access granted".to_string(),
                (_, Some("skip"), _) => "skip it".to_string(),
                (Kind::Question, Some(n), _) => match n
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|i| item.options.get(i))
                {
                    Some(option) => format!("option {n} \"{option}\""),
                    None => format!("option {n}"),
                },
                (_, _, Some(true)) => "done".to_string(),
                (_, _, Some(false)) => "not done".to_string(),
                _ => "answered".to_string(),
            };
            if let (false, Some(note)) = (is_other, text.filter(|t| !t.is_empty())) {
                what.push_str(&format!(" | note: {note}"));
            }
            what
        }
    };
    cut(format!(
        "Owner answered inbox item {} ({} \"{}\"): {what}",
        item.id,
        item.kind.as_str(),
        item.title
    ))
}

/// The context to give the lead: a line per answer it has not seen (each is marked seen, and is
/// left out when that fails, so it is never given twice), then, with `start`, the count of open
/// items. Empty when there is nothing to say.
pub fn notice(inbox: &Inbox, start: bool) -> String {
    let list = inbox.list();
    let mut lines: Vec<String> = list
        .items
        .iter()
        .filter(|e| e.item.status == Status::Answered && !e.item.seen)
        .take(MAX_ANSWERS)
        .filter(|e| inbox.seen(e.item.id).is_ok())
        .map(|e| answer_line(&e.item))
        .collect();
    if start {
        let open = list
            .items
            .iter()
            .filter(|e| e.item.status == Status::Open)
            .count();
        if open > 0 {
            lines.push(format!("Inbox: {open} open item(s) need the owner"));
        }
    }
    lines.join("\n")
}
