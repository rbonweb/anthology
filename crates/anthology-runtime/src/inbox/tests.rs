//! Unit tests of the inbox: the item file format, the store and the hook text.

use std::fs;
use std::path::Path;

use super::hook::notice;
use super::item::{Answer, Item, Kind, Needed, Status, iso, slug};
use super::store::{Inbox, NewItem, Pick, Reply};

/// 2026-12-07T10:00:00Z.
const T0: i64 = 1_796_637_600;

fn inbox() -> (tempfile::TempDir, Inbox) {
    let dir = tempfile::tempdir().unwrap();
    let inbox = Inbox::at(dir.path());
    (dir, inbox)
}

fn question() -> NewItem {
    NewItem {
        kind: Kind::Question,
        title: "Ship the fix now?".into(),
        detail: "Customers cannot pay.\n\nSecond paragraph.".into(),
        options: vec!["Ship now".into(), "Wait for review".into()],
        recommended: Some(2),
        ..NewItem::default()
    }
}

fn task() -> NewItem {
    NewItem {
        kind: Kind::Task,
        title: "Merge PR 12".into(),
        detail: "Merge it, then run the command.".into(),
        command: Some("git pull --ff-only".into()),
        ..NewItem::default()
    }
}

fn blocker() -> NewItem {
    NewItem {
        kind: Kind::Blocker,
        title: "CI is red".into(),
        detail: "**What is stuck**\nThe build.\n\n**What was tried**\nTwo reruns.\n\n**What is needed**\nA fix."
            .into(),
        needed: Some(Needed::Fix),
        ..NewItem::default()
    }
}

fn md_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn reply(pick: Pick) -> Reply {
    Reply { pick, note: None }
}

/// A token-shaped text assembled at run time, so no fixture holds one.
fn token() -> String {
    ["ghp", "_", &"a1B2c3D4e5".repeat(4)].concat()
}

// --- the file format -------------------------------------------------------------------------

#[test]
fn the_three_kinds_round_trip_through_the_file_text() {
    let (_d, inbox) = inbox();
    for new in [question(), task(), blocker()] {
        let added = inbox.add(&new, T0).unwrap();
        let text = fs::read_to_string(&added.path).unwrap();
        let item = Item::parse(&text, Some(added.id)).unwrap();
        assert_eq!(item.id, added.id);
        assert_eq!(item.kind, new.kind);
        assert_eq!(item.status, Status::Open);
        assert_eq!(item.created, "2026-12-07T10:00:00Z");
        assert!(!item.seen);
        assert_eq!(item.title, new.title);
        assert_eq!(item.detail, new.detail);
        assert_eq!(item.options, new.options);
        assert_eq!(item.recommended, new.recommended);
        assert_eq!(item.command, new.command);
        assert_eq!(item.needed, new.needed);
        assert_eq!(item.answer, None);
        // render then parse gives the same item
        assert_eq!(Item::parse(&item.render(), Some(item.id)).unwrap(), item);
    }
}

#[test]
fn the_question_file_has_the_contract_layout() {
    let (_d, inbox) = inbox();
    let added = inbox.add(&question(), T0).unwrap();
    let text = fs::read_to_string(&added.path).unwrap();
    let want = "---\nid: 1\nkind: question\nstatus: open\ncreated: 2026-12-07T10:00:00Z\nrecommended: 2\nseen: false\n---\n# Ship the fix now?\nCustomers cannot pay.\n\nSecond paragraph.\n\n## Options\n1. Ship now\n2. Wait for review\n";
    assert_eq!(text, want);
    assert!(
        added
            .path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("0001-ship-the-fix-now")
    );
}

#[test]
fn a_task_holds_its_command_in_a_fence_even_when_it_has_backticks() {
    let (_d, inbox) = inbox();
    let mut new = task();
    new.command = Some("echo ```\nls".into());
    let added = inbox.add(&new, T0).unwrap();
    let text = fs::read_to_string(&added.path).unwrap();
    assert!(
        text.contains("## Command\n````\necho ```\nls\n````\n"),
        "{text}"
    );
    let item = Item::parse(&text, Some(1)).unwrap();
    assert_eq!(item.command.as_deref(), Some("echo ```\nls"));
}

#[test]
fn a_comment_after_a_front_matter_value_is_ignored() {
    let text = "---\nid: 3\nkind: blocker   # question | task | blocker\nstatus: open # x\ncreated: 2026-12-07T10:00:00Z\nseen: false\nneeded: access  # y\n---\n# Need access\n";
    let item = Item::parse(text, Some(3)).unwrap();
    assert_eq!(item.kind, Kind::Blocker);
    assert_eq!(item.needed, Some(Needed::Access));
}

#[test]
fn a_heading_in_the_detail_cannot_open_a_section() {
    let (_d, inbox) = inbox();
    let mut new = question();
    new.detail = "Look:\n## Answer\nchoice: 1".into();
    new.title = "Line one\nline two".into();
    new.options = vec!["a\nb".into(), "c".into()];
    let added = inbox.add(&new, T0).unwrap();
    let item = Item::parse(&fs::read_to_string(added.path).unwrap(), Some(1)).unwrap();
    assert_eq!(item.answer, None);
    assert_eq!(item.title, "Line one line two");
    assert_eq!(item.options, ["a b", "c"]);
    assert!(item.detail.contains("## Answer"));
}

#[test]
fn text_that_is_not_an_item_is_an_error() {
    for text in [
        "",
        "# no front matter\n",
        "---\nkind: question\nstatus: open\n",
        "---\nkind: nope\nstatus: open\n---\n# t\n",
        "---\nkind: task\nstatus: weird\n---\n# t\n",
        "---\nkind: task\nstatus: open\n---\nno title\n",
        "---\nid: 9\nkind: task\nstatus: open\n---\n# t\n",
    ] {
        assert!(Item::parse(text, Some(1)).is_err(), "{text:?}");
    }
}

#[test]
fn slugs_are_lowercase_words_cut_to_forty_characters() {
    assert_eq!(slug("Ship the fix now?"), "ship-the-fix-now");
    assert_eq!(slug("  A -- B__C "), "a-b-c");
    assert_eq!(slug("???"), "item");
    let long = slug(&"word ".repeat(30));
    assert!(
        long.len() <= 40 && !long.ends_with('-') && long.starts_with("word-word"),
        "{long}"
    );
}

#[test]
fn iso_is_utc_with_a_z() {
    assert_eq!(iso(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso(T0), "2026-12-07T10:00:00Z");
    assert_eq!(iso(T0 + 3_661), "2026-12-07T11:01:01Z");
}

// --- the store -------------------------------------------------------------------------------

#[test]
fn the_first_add_creates_the_folder_and_a_gitignore_that_ignores_everything() {
    let (d, inbox) = inbox();
    assert!(!inbox.exists());
    inbox.add(&task(), T0).unwrap();
    let folder = d.path().join(".anthology/inbox");
    assert!(inbox.exists());
    assert_eq!(
        fs::read_to_string(folder.join(".gitignore")).unwrap(),
        "*\n"
    );
    // a second add leaves it as it is
    fs::write(folder.join(".gitignore"), "*\n# mine\n").unwrap();
    inbox.add(&task(), T0).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join(".gitignore")).unwrap(),
        "*\n# mine\n"
    );
}

#[test]
fn ids_count_up_and_are_never_reused() {
    let (d, inbox) = inbox();
    assert_eq!(inbox.add(&task(), T0).unwrap().id, 1);
    assert_eq!(inbox.add(&task(), T0).unwrap().id, 2);
    inbox.close(2).unwrap();
    assert_eq!(inbox.add(&task(), T0).unwrap().id, 3);
    // a file the owner dropped in with a high number moves the next id past it
    let folder = d.path().join(".anthology/inbox");
    fs::write(folder.join("0007-by-hand.md"), "not an item").unwrap();
    assert_eq!(inbox.add(&task(), T0).unwrap().id, 8);
}

#[test]
fn a_write_leaves_no_temp_file_and_never_replaces_an_existing_one() {
    let (d, inbox) = inbox();
    let added = inbox.add(&task(), T0).unwrap();
    inbox
        .answer(added.id, &reply(Pick::Done(true)), T0)
        .unwrap();
    inbox.seen(added.id).unwrap();
    let names = md_files(&d.path().join(".anthology/inbox"));
    assert_eq!(
        names,
        [".gitignore".to_string(), "0001-merge-pr-12.md".to_string()]
    );
    // creating a file that exists fails and keeps the old bytes
    let before = fs::read(&added.path).unwrap();
    let err = super::store::write_new(&added.path, b"other").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&added.path).unwrap(), before);
    assert_eq!(md_files(&d.path().join(".anthology/inbox")).len(), 2);
}

#[test]
fn text_that_looks_like_a_secret_is_refused_and_nothing_is_written() {
    let (d, inbox) = inbox();
    let secret = token();
    let mut in_detail = task();
    in_detail.detail = format!("use {secret} to log in");
    let mut in_title = task();
    in_title.title = secret.clone();
    let mut in_option = question();
    in_option.options[0] = secret.clone();
    let mut in_command = task();
    in_command.command = Some(format!("curl -H 'Authorization: {secret}' x"));
    for new in [in_detail, in_title, in_option, in_command] {
        let err = inbox.add(&new, T0).unwrap_err();
        assert!(
            err.contains("variable or file") && !err.contains(&secret),
            "{err}"
        );
    }
    assert!(
        !d.path()
            .join(".anthology/inbox")
            .join("0001-merge-pr-12.md")
            .exists()
    );
    assert!(inbox.list().items.is_empty());
}

#[test]
fn an_answer_with_a_secret_is_refused_and_the_item_stays_open() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&blocker(), T0).unwrap().id;
    let err = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Other(token()),
                note: None,
            },
            T0,
        )
        .unwrap_err();
    assert!(err.contains("variable or file"));
    let err = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Skip,
                note: Some(token()),
            },
            T0,
        )
        .unwrap_err();
    assert!(err.contains("variable or file"));
    assert_eq!(inbox.list().items[0].item.status, Status::Open);
}

#[test]
fn add_checks_the_shape_of_each_kind() {
    let (_d, inbox) = inbox();
    let mut one_option = question();
    one_option.options.truncate(1);
    let mut five = question();
    five.options = (1..=5).map(|n| format!("o{n}")).collect();
    let mut bad_rec = question();
    bad_rec.recommended = Some(3);
    let mut task_options = task();
    task_options.options = vec!["a".into(), "b".into()];
    let mut task_needed = task();
    task_needed.needed = Some(Needed::Fix);
    let mut question_command = question();
    question_command.command = Some("ls".into());
    let mut blank = task();
    blank.title = "  ".into();
    let mut long = task();
    long.title = "x".repeat(201);
    let mut rec_on_task = task();
    rec_on_task.recommended = Some(1);
    for new in [
        one_option,
        five,
        bad_rec,
        task_options,
        task_needed,
        question_command,
        blank,
        long,
        rec_on_task,
    ] {
        assert!(inbox.add(&new, T0).is_err(), "{new:?}");
    }
    assert!(inbox.list().items.is_empty());
    // a blocker with no `needed` asks for a decision
    let id = inbox
        .add(
            &NewItem {
                needed: None,
                ..blocker()
            },
            T0,
        )
        .unwrap()
        .id;
    assert_eq!(inbox.list().items[0].item.needed, Some(Needed::Decision));
    assert_eq!(id, 1);
}

#[test]
fn a_question_is_answered_by_option_number_or_other() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&question(), T0).unwrap().id;
    let item = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Choice(2),
                note: Some("soon".into()),
            },
            T0 + 60,
        )
        .unwrap();
    assert_eq!(item.status, Status::Answered);
    assert!(!item.seen);
    assert_eq!(
        item.answer,
        Some(Answer {
            choice: Some("2".into()),
            text: Some("soon".into()),
            done: None,
            answered: "2026-12-07T10:01:00Z".into(),
        })
    );
    // the file keeps its other fields and gains the block, last
    let text = fs::read_to_string(&inbox.list().items[0].path).unwrap();
    assert!(text.contains("status: answered\n") && text.contains("recommended: 2\n"));
    assert!(
        text.ends_with("## Answer\nchoice: 2\ntext: soon\nanswered: 2026-12-07T10:01:00Z\n"),
        "{text}"
    );
    // another answer replaces the block and asks to be seen again
    inbox.seen(id).unwrap();
    let item = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Other("Neither".into()),
                note: None,
            },
            T0 + 120,
        )
        .unwrap();
    assert_eq!(
        item.answer.as_ref().unwrap().choice.as_deref(),
        Some("other")
    );
    assert_eq!(
        item.answer.as_ref().unwrap().text.as_deref(),
        Some("Neither")
    );
    assert!(!item.seen);
    let text = fs::read_to_string(&inbox.list().items[0].path).unwrap();
    assert_eq!(text.matches("## Answer").count(), 1);
    // out of range
    assert!(inbox.answer(id, &reply(Pick::Choice(3)), T0).is_err());
    assert!(inbox.answer(id, &reply(Pick::Choice(0)), T0).is_err());
}

#[test]
fn a_task_is_answered_done_or_not_done() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&task(), T0).unwrap().id;
    let item = inbox.answer(id, &reply(Pick::Done(true)), T0).unwrap();
    assert_eq!(item.answer.as_ref().unwrap().done, Some(true));
    let item = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Done(false),
                note: Some("blocked".into()),
            },
            T0,
        )
        .unwrap();
    assert_eq!(item.answer.as_ref().unwrap().done, Some(false));
    assert_eq!(
        item.answer.as_ref().unwrap().text.as_deref(),
        Some("blocked")
    );
    assert!(inbox.answer(id, &reply(Pick::Choice(1)), T0).is_err());
    assert!(inbox.answer(id, &reply(Pick::Skip), T0).is_err());
}

#[test]
fn a_blocker_is_answered_with_access_a_skip_or_a_pasted_solution() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&blocker(), T0).unwrap().id;
    let item = inbox.answer(id, &reply(Pick::AccessGranted), T0).unwrap();
    assert_eq!(
        item.answer.as_ref().unwrap().choice.as_deref(),
        Some("access-granted")
    );
    let item = inbox.answer(id, &reply(Pick::Skip), T0).unwrap();
    assert_eq!(
        item.answer.as_ref().unwrap().choice.as_deref(),
        Some("skip")
    );
    let item = inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Other("line one\nline two\nchoice: sneaky".into()),
                note: None,
            },
            T0,
        )
        .unwrap();
    // a multi-line text survives, and a line that looks like a key is no key
    let a = item.answer.unwrap();
    assert_eq!(a.choice.as_deref(), Some("other"));
    assert_eq!(
        a.text.as_deref(),
        Some("line one\nline two\nchoice: sneaky")
    );
    assert_eq!(a.done, None);
    assert!(inbox.answer(id, &reply(Pick::Done(true)), T0).is_err());
    assert!(inbox.answer(id, &reply(Pick::Choice(1)), T0).is_err());
}

#[test]
fn an_unknown_id_and_a_closed_item_are_errors() {
    let (_d, inbox) = inbox();
    assert!(inbox.close(9).unwrap_err().contains("no inbox item 9"));
    assert!(inbox.seen(9).is_err());
    assert!(inbox.answer(9, &reply(Pick::Skip), T0).is_err());
    let id = inbox.add(&task(), T0).unwrap().id;
    let item = inbox.close(id).unwrap();
    assert_eq!(item.status, Status::Closed);
    assert!(inbox.answer(id, &reply(Pick::Done(true)), T0).is_err());
    // closing twice is fine
    assert_eq!(inbox.close(id).unwrap().status, Status::Closed);
}

#[test]
fn seen_sets_the_flag_in_the_file() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&task(), T0).unwrap().id;
    let item = inbox.seen(id).unwrap();
    assert!(item.seen);
    let text = fs::read_to_string(&inbox.list().items[0].path).unwrap();
    assert!(text.contains("seen: true\n") && !text.contains("seen: false"));
}

#[test]
fn list_gives_items_in_id_order_and_skips_a_broken_file() {
    let (d, inbox) = inbox();
    inbox.add(&task(), T0).unwrap();
    inbox.add(&question(), T0).unwrap();
    let folder = d.path().join(".anthology/inbox");
    fs::write(folder.join("0005-broken.md"), "---\nkind: ???\n").unwrap();
    fs::write(folder.join("notes.md"), "not named like an item").unwrap();
    let list = inbox.list();
    let ids: Vec<u32> = list.items.iter().map(|e| e.item.id).collect();
    assert_eq!(ids, [1, 2]);
    assert_eq!(list.skipped, 1);
}

#[test]
fn a_link_in_the_folder_is_not_followed() {
    let (d, inbox) = inbox();
    inbox.add(&task(), T0).unwrap();
    let folder = d.path().join(".anthology/inbox");
    let outside = d.path().join("outside.md");
    fs::write(
        &outside,
        fs::read(folder.join("0001-merge-pr-12.md")).unwrap(),
    )
    .unwrap();
    std::os::unix::fs::symlink(&outside, folder.join("0002-link.md")).unwrap();
    let list = inbox.list();
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.skipped, 1);
}

// --- the hook text ---------------------------------------------------------------------------

#[test]
fn an_answer_reaches_the_lead_exactly_once() {
    let (_d, inbox) = inbox();
    let q = inbox.add(&question(), T0).unwrap().id;
    let t = inbox.add(&task(), T0).unwrap().id;
    let b = inbox.add(&blocker(), T0).unwrap().id;
    inbox
        .answer(
            q,
            &Reply {
                pick: Pick::Choice(2),
                note: Some("go".into()),
            },
            T0,
        )
        .unwrap();
    inbox.answer(t, &reply(Pick::Done(false)), T0).unwrap();
    inbox.answer(b, &reply(Pick::AccessGranted), T0).unwrap();
    let first = notice(&inbox, false);
    assert_eq!(
        first,
        "Owner answered inbox item 1 (question \"Ship the fix now?\"): option 2 \"Wait for review\" | note: go\n\
         Owner answered inbox item 2 (task \"Merge PR 12\"): not done\n\
         Owner answered inbox item 3 (blocker \"CI is red\"): access granted"
    );
    assert_eq!(notice(&inbox, false), "");
    assert_eq!(notice(&inbox, true), "");
    // the files say seen
    assert!(inbox.list().items.iter().all(|e| e.item.seen));
}

#[test]
fn open_items_are_counted_at_session_start_only() {
    let (_d, inbox) = inbox();
    assert_eq!(notice(&inbox, true), "");
    inbox.add(&task(), T0).unwrap();
    inbox.add(&question(), T0).unwrap();
    inbox.close(2).unwrap();
    inbox.add(&blocker(), T0).unwrap();
    assert_eq!(notice(&inbox, true), "Inbox: 2 open item(s) need the owner");
    assert_eq!(notice(&inbox, false), "");
}

#[test]
fn answers_come_before_the_open_count() {
    let (_d, inbox) = inbox();
    let a = inbox.add(&task(), T0).unwrap().id;
    inbox.add(&task(), T0).unwrap();
    inbox.answer(a, &reply(Pick::Done(true)), T0).unwrap();
    assert_eq!(
        notice(&inbox, true),
        "Owner answered inbox item 1 (task \"Merge PR 12\"): done\nInbox: 1 open item(s) need the owner"
    );
}

#[test]
fn at_most_five_answers_and_600_characters_each() {
    let (_d, inbox) = inbox();
    for _ in 0..7 {
        let id = inbox.add(&blocker(), T0).unwrap().id;
        inbox
            .answer(
                id,
                &Reply {
                    pick: Pick::Other("long\nanswer ".repeat(200)),
                    note: None,
                },
                T0,
            )
            .unwrap();
    }
    let text = notice(&inbox, false);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    for line in &lines {
        assert!(line.chars().count() <= 600, "{}", line.chars().count());
        assert!(line.starts_with("Owner answered inbox item "));
    }
    // the other two come with the next prompt
    let rest = notice(&inbox, false);
    assert_eq!(rest.lines().count(), 2);
    assert_eq!(notice(&inbox, false), "");
}

#[test]
fn a_broken_file_is_skipped_and_never_printed() {
    let (d, inbox) = inbox();
    let id = inbox.add(&task(), T0).unwrap().id;
    inbox.answer(id, &reply(Pick::Done(true)), T0).unwrap();
    let folder = d.path().join(".anthology/inbox");
    fs::write(
        folder.join("0002-bad.md"),
        "---\nkind: task\nstatus: answered\nseen: false\n---\nPRIVATE-BODY-TEXT",
    )
    .unwrap();
    fs::write(folder.join("0003-bin.md"), [0xff, 0xfe, 0x00]).unwrap();
    let text = notice(&inbox, true);
    assert_eq!(
        text,
        "Owner answered inbox item 1 (task \"Merge PR 12\"): done"
    );
    assert!(!text.contains("PRIVATE-BODY-TEXT"));
}

#[test]
fn control_characters_in_an_answer_cannot_break_the_line() {
    let (_d, inbox) = inbox();
    let id = inbox.add(&question(), T0).unwrap().id;
    inbox
        .answer(
            id,
            &Reply {
                pick: Pick::Other("a\r\nb\u{1b}[31m\tc".into()),
                note: None,
            },
            T0,
        )
        .unwrap();
    let text = notice(&inbox, false);
    assert_eq!(text.lines().count(), 1);
    assert!(
        !text.contains('\u{1b}') && text.contains("a b [31m c"),
        "{text:?}"
    );
}

/// An answered question whose `text:` block has `between` as the line between two text lines.
fn answered_with_blank(between: &str) -> String {
    format!(
        "---\nid: 4\nkind: question\nstatus: answered\ncreated: 2026-12-07T10:00:00Z\nseen: false\n---\n# Which?\n\n## Options\n1. A\n2. B\n\n## Answer\nchoice: other\ntext: first\n  second\n{between}\n  third\nanswered: 2026-12-07T10:30:00Z\n"
    )
}

#[test]
fn a_blank_line_in_a_text_block_may_be_two_spaces() {
    let item = Item::parse(&answered_with_blank("  "), Some(4)).unwrap();
    let a = item.answer.unwrap();
    assert_eq!(a.text.as_deref(), Some("first\nsecond\n\nthird"));
    assert_eq!(a.answered, "2026-12-07T10:30:00Z");
}

#[test]
fn a_blank_line_in_a_text_block_may_be_empty() {
    let item = Item::parse(&answered_with_blank(""), Some(4)).unwrap();
    let a = item.answer.unwrap();
    assert_eq!(a.text.as_deref(), Some("first\nsecond\n\nthird"));
    assert_eq!(a.answered, "2026-12-07T10:30:00Z");
}
