// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::ops::Range;
use std::sync::{Arc, Mutex};
use torchsnap_gadget_sdk::images::ImageFormat;

use torchsnap_gadget_sdk::logging::Level;
use torchsnap_gadget_sdk::sql_storage::{self, SqlError, SqlHandle};
use torchsnap_gadget_sdk::testing::{self, Fakes, TestGadget, TestSession};
use torchsnap_gadget_sdk::time;
use torchsnap_gadget_ui::Effect;
use torchsnap_gadget_ui::excerpt::{self, Asks, ExcerptAsk};
use torchsnap_gadget_ui::ui::primitives::VirtualListProps;
use torchsnap_gadget_ui::ui::tokens::{Color, TextSize, TimeStyle};
use torchsnap_gadget_ui::ui::{Primitive, Size};

use super::*;
use crate::test_support::{content, copy, copy_text, drop_blob, found, number};
use crate::{Msg, history};
use torchsnap_gadget_sdk::clipboard::ClipFormat;

/// A time the rows show. The copies of a test move on from it.
const COPIED: i64 = 1_793_527_200;

type Tree = Primitive<String>;

fn started() -> (TestGadget<ClipboardGadget>, SqlHandle) {
    let gadget = testing::start::<ClipboardGadget>().expect("the gadget starts");
    (gadget, sql_storage::connection())
}

fn open(gadget: &TestGadget<ClipboardGadget>, query: &str) -> TestSession<HistoryView> {
    testing::open::<HistoryView>(gadget, OpenRequest::new(query)).expect("the view opens")
}

/// The history list of a tree.
fn list(view: &Tree) -> &VirtualListProps<Tree> {
    fn find(node: &Tree) -> Option<&VirtualListProps<Tree>> {
        match node {
            Primitive::VirtualList(list) => Some(list),
            Primitive::Div(div) => div.children.iter().find_map(find),
            _ => None,
        }
    }
    find(view).expect("a list")
}

/// A row of the history list as the user sees it.
struct Row {
    key: String,
    title: String,
    icon: Option<Icon>,
    time: Option<i64>,
    actions: Actions<String>,
}

/// The first node of `node` in tree order that `pick` takes.
fn first<'t, T>(node: &'t Tree, pick: &impl Fn(&'t Tree) -> Option<T>) -> Option<T> {
    if let Some(found) = pick(node) {
        return Some(found);
    }
    match node {
        Primitive::Div(div) => div.children.iter().find_map(|child| first(child, pick)),
        Primitive::Actionable(actionable) => first(&actionable.child, pick),
        _ => None,
    }
}

fn rows(view: &Tree) -> Vec<Row> {
    list(view)
        .rows
        .built()
        .iter()
        .map(|row| {
            let Primitive::Actionable(row) = row else {
                panic!("a row is an actionable, got {row:?}");
            };
            Row {
                key: row.key.clone(),
                title: row.label.as_str().to_owned(),
                icon: first(&row.child, &|node| match node {
                    Primitive::Icon(icon) => Some(icon.icon.clone()),
                    _ => None,
                }),
                time: first(&row.child, &|node| match node {
                    Primitive::Time(time) => Some(time.unix_seconds),
                    _ => None,
                }),
                actions: row.actions.clone(),
            }
        })
        .collect()
}

fn keys(view: &Tree) -> Vec<String> {
    rows(view).into_iter().map(|row| row.key).collect()
}

fn titles(view: &Tree) -> Vec<String> {
    rows(view).into_iter().map(|row| row.title).collect()
}

/// The title, the description and the icon of the empty state at the
/// root of a tree.
fn empty_state(view: &Tree) -> (String, Option<String>, Option<Icon>) {
    let icon = first(view, &|node| match node {
        Primitive::Icon(icon) => Some(icon.icon.clone()),
        _ => None,
    });
    let mut texts = Vec::new();
    view.walk(&mut |node| {
        if let Primitive::Text(text) = node {
            texts.push(text.text.as_str().to_owned());
        }
    });
    let mut texts = texts.into_iter();
    (texts.next().expect("a title"), texts.next(), icon)
}

fn hero(name: &str) -> Icon {
    Icon::Hero(name.into())
}

// =========================================================
// The list
// =========================================================

#[test]
fn open_lists_the_whole_history_newest_first_as_an_excerpt() {
    let (gadget, db) = started();
    // More rows than the first excerpt holds.
    let ids: Vec<String> = (0..400)
        .map(|n| copy_text(&db, COPIED + n, &format!("entry {n}")))
        .collect();

    let session = open(&gadget, "");
    let view = session.tree();

    assert_eq!((list(view).total, list(view).offset), (400, 0));
    // With no ask from the host the first excerpt takes the rows the node
    // budget holds.
    let row_nodes = list(view).rows.built()[0].node_count();
    let budget = excerpt::MAX_EXCERPT_NODES as usize;
    assert_eq!(
        keys(view).len(),
        (budget / row_nodes).min(excerpt::MAX_EXCERPT_ITEMS as usize),
        "the first excerpt fills the node budget"
    );
    assert!(keys(view).len() < 400, "and is shorter than the history");
    assert_eq!(keys(view)[0], ids[399]);
    assert_eq!(keys(view)[1], ids[398]);
    let first = rows(view).swap_remove(0);
    assert_eq!(first.title, "entry 399");
    assert_eq!(first.icon, Some(hero("document-text")));
    assert_eq!(first.time, Some(1_793_527_599));
    let actions = &first.actions;
    let primary = actions.primary.as_ref().expect("a primary action");
    assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
    assert_eq!(
        primary.command,
        serde_json::to_string(&HistoryMsg::Paste(ids[399].clone())).unwrap()
    );
    let delete = actions.delete.as_ref().expect("a delete action");
    assert_eq!(delete.label.as_deref(), Some("Remove"));
    assert!(!delete.destructive, "removing one entry asks nothing");
    assert_eq!(
        delete.command,
        serde_json::to_string(&HistoryMsg::Remove(ids[399].clone())).unwrap()
    );
}

#[test]
fn a_history_row_is_compact_with_its_copy_time_under_its_title() {
    let (gadget, db) = started();
    copy_text(&db, COPIED, "cargo test");

    let session = open(&gadget, "");
    let view = session.tree();

    assert_eq!(list(view).row_height, 44.0);
    let Primitive::Actionable(actionable) = &list(view).rows.built()[0] else {
        panic!("a row is an actionable");
    };
    let Primitive::Div(row) = &actionable.child else {
        panic!("the actionable holds the row");
    };
    assert_eq!(row.sizing.size.height, Size::Points(44.0));
    let [_icon, Primitive::Div(texts)] = &row.children[..] else {
        panic!(
            "the row holds its icon and its texts, nothing at its end: {:?}",
            row.children
        );
    };
    let [Primitive::Text(title), Primitive::Time(time)] = &texts.children[..] else {
        panic!("the time stands under the title: {:?}", texts.children);
    };
    assert_eq!(
        (title.text.as_str(), title.size),
        ("cargo test", TextSize::Sm)
    );
    assert_eq!(
        (time.unix_seconds, time.size, time.style, time.color),
        (
            1_793_527_200,
            TextSize::Xs,
            TimeStyle::Relative,
            Color::TextSecondary
        )
    );
}

#[test]
fn each_format_has_its_icon() {
    let (gadget, db) = started();
    // The oldest first, so the list shows them in the order below.
    copy(&db, COPIED + 1, &[content(ClipFormat::Rtf, b"{\\rtf1 x}")]);
    copy(&db, COPIED + 2, &[content(ClipFormat::Html, b"<b>x</b>")]);
    copy(
        &db,
        COPIED + 3,
        &[content(ClipFormat::Files, b"/tmp/a.txt")],
    );
    copy(
        &db,
        COPIED + 4,
        &[content(ClipFormat::Image(ImageFormat::Png), b"png")],
    );
    copy_text(&db, COPIED + 5, "t");

    let session = open(&gadget, "");

    let icons: Vec<Option<Icon>> = rows(session.tree())
        .into_iter()
        .map(|row| row.icon)
        .collect();
    assert_eq!(
        icons,
        [
            Some(hero("document-text")),
            Some(hero("photo")),
            Some(hero("folder")),
            Some(hero("code-bracket")),
            Some(hero("document")),
        ]
    );
}

#[test]
fn a_query_narrows_the_history_and_keeps_its_order() {
    let (gadget, db) = started();
    let old = copy_text(&db, COPIED, "apple pie");
    let mid = copy_text(&db, COPIED + 1, "banana");
    let new = copy_text(&db, COPIED + 2, "apple juice");

    let mut session = open(&gadget, "apple");
    assert_eq!(keys(session.tree()), [new.clone(), old.clone()]);

    drop(session.query("banana"));
    assert_eq!(keys(session.tree()), std::slice::from_ref(&mid));
    drop(session.query("  "));
    assert_eq!(keys(session.tree()), [new, mid, old]);
}

#[test]
fn an_empty_history_and_a_query_without_match_say_so() {
    let (gadget, db) = started();
    let mut session = open(&gadget, "");
    assert_eq!(
        empty_state(session.tree()),
        (
            "Clipboard history is empty".into(),
            Some("Copied text, images and files show up here".into()),
            Some(hero("clipboard-document-list")),
        )
    );

    copy_text(&db, COPIED, "apple");
    drop(session.query("cherry"));
    assert_eq!(
        empty_state(session.tree()),
        (
            "No matches found".into(),
            None,
            Some(hero("clipboard-document-list")),
        )
    );
}

#[test]
fn a_failed_search_says_so_with_its_error() {
    let (gadget, db) = started();
    db.execute("DROP TABLE clipboard_entries", &[])
        .expect("drop the table");

    let session = open(&gadget, "");
    let (title, description, icon) = empty_state(session.tree());

    assert_eq!(title, "Search failed");
    assert!(
        description
            .as_deref()
            .is_some_and(|text| text.contains("no such table")),
        "{description:?}"
    );
    assert_eq!(icon, Some(hero("exclamation-triangle")));
}

/// A launcher view is as tall as its content unless its root asks for
/// all of the area (ADR 127); the history takes all of it, whatever it
/// holds.
#[test]
fn the_history_asks_for_the_whole_height_of_the_launchers_view_area() {
    let (gadget, db) = started();
    copy_text(&db, COPIED, "apple");

    let session = open(&gadget, "");

    let Primitive::Div(root) = session.tree() else {
        panic!("the history is a list with detail, a div");
    };
    assert_eq!(root.sizing.min.height, Size::Fraction(1.0));
}

// =========================================================
// The titles
// =========================================================

#[test]
fn a_text_of_whitespace_or_invisible_characters_gets_a_title_of_its_own() {
    let (gadget, db) = started();
    let texts = [
        "\n\n",
        "\r\n",
        " ",
        "   ",
        "\t",
        "\u{200B}\u{200D}",
        "\u{00A0} \n",
    ];
    for (at, text) in (COPIED..).zip(texts) {
        copy_text(&db, at, text);
    }

    let session = open(&gadget, "");

    assert_eq!(
        titles(session.tree()),
        [
            "Blank text (3 characters)",
            "Blank text (2 characters)",
            "1 tab",
            "3 spaces",
            "1 space",
            "1 line break",
            "2 line breaks",
        ]
    );
}

#[test]
fn a_row_shows_its_text_on_one_line_from_the_first_visible_character() {
    let (gadget, db) = started();
    let texts = [
        "first\nsecond",
        "a\tb",
        "  several   spaces\r\nand a break",
        &format!("{}hello", " ".repeat(45)),
        &format!("{}hello", "\u{200B}".repeat(45)),
        &format!("{}hello", "\u{0001}".repeat(45)),
        &format!("{}hello", "\u{200D}".repeat(45)),
        "a text that is longer than the forty characters a row shows",
    ];
    for (at, text) in (COPIED..).zip(texts) {
        copy_text(&db, at, text);
    }

    let session = open(&gadget, "");

    assert_eq!(
        titles(session.tree()),
        [
            "a text that is longer than the forty cha…",
            "hello",
            "hello",
            "hello",
            "hello",
            "several spaces and a break",
            "a b",
            "first second",
        ]
    );
}

// =========================================================
// Changes
// =========================================================

#[test]
fn a_change_of_the_history_reloads_and_an_unchanged_one_sends_no_tree() {
    let (gadget, db) = started();
    let first = copy_text(&db, COPIED, "apple");
    let mut session = open(&gadget, "");
    let before = session.tree().clone();

    drop(session.notify(&HistoryMsg::Changed));
    assert_eq!(*session.tree(), before);

    let second = copy_text(&db, COPIED + 1, "banana");
    drop(session.notify(&HistoryMsg::Changed));
    assert_eq!(keys(session.tree()), [second, first]);
}

#[test]
fn an_entry_that_comes_to_the_front_keeps_its_row_key() {
    let (gadget, db) = started();
    let old = copy_text(&db, COPIED, "apple");
    let new = copy_text(&db, COPIED + 1, "banana");
    let mut session = open(&gadget, "");

    history::bring_to_front(&db, &old, COPIED + 2).expect("the entry moves");
    drop(session.notify(&HistoryMsg::Changed));

    assert_eq!(keys(session.tree()), [old, new]);
}

#[test]
fn an_event_the_history_does_not_handle_changes_nothing() {
    let (gadget, db) = started();
    copy_text(&db, COPIED, "apple");
    let mut session = open(&gadget, "");
    let before = session.tree().clone();

    let cmd = session.setting("retention_days", serde_json::json!(7));

    assert_eq!(*session.tree(), before);
    assert!(cmd.effects().is_empty());
}

// =========================================================
// Rows behind the list
// =========================================================

#[test]
fn rows_deleted_under_the_list_stay_as_stand_ins_of_their_own() {
    let (gadget, db) = started();
    let ids: Vec<String> = (0..3)
        .map(|n| copy_text(&db, COPIED + n, &format!("entry {n}")))
        .collect();
    let mut session = open(&gadget, "");
    history::remove(&db, &ids[0]).expect("the entry goes");
    history::remove(&db, &ids[1]).expect("the entry goes");

    drop(session.scroll_to("history", 0, 10));

    assert_eq!(list(session.tree()).total, 3);
    assert_eq!(keys(session.tree()), [ids[2].as_str(), "gone-2", "gone-1"]);
    assert_eq!(
        titles(session.tree()),
        ["entry 2", "Entry not available", "Entry not available"]
    );
}

#[test]
fn a_failed_row_query_is_logged_and_leaves_stand_ins() {
    let (gadget, db) = started();
    copy_text(&db, COPIED, "apple");
    copy_text(&db, COPIED + 1, "banana");
    let mut session = open(&gadget, "");
    db.execute("DROP TABLE clipboard_entries", &[])
        .expect("drop the table");
    testing::Fakes::current().take_logs();

    drop(session.scroll_to("history", 0, 10));

    assert_eq!(keys(session.tree()), ["gone-2", "gone-1"]);
    let warnings = testing::Fakes::current().take_messages(Level::Warn);
    assert!(
        warnings
            .iter()
            .any(|warning| warning.contains("no such table")),
        "{warnings:?}"
    );
}

#[test]
fn the_history_builds_rows_only_for_the_excerpt_the_host_is_sent() {
    let (_gadget, _db) = started();
    // Numbers without entries behind them, newest first, so the test stores
    // nothing.
    let seqs: Vec<i64> = (0..1_000).rev().collect();
    let view = HistoryView {
        query: String::new(),
        found: Ok(seqs.into()),
        detail: None,
    };
    let mut tree = view.view();

    let rows = history_rows(&mut tree).expect("the view holds the history list");
    assert!(rows.is_source(), "the view builds no row itself");
    assert_eq!(rows.len(), 1_000);
    // The list's source again, counting the ranges the cut asks it for.
    let asked: Arc<Mutex<Vec<Range<usize>>>> = Arc::default();
    let log = Arc::clone(&asked);
    let inner = std::mem::take(rows);
    *rows = ui::RowSource::new(inner.len(), move |range: Range<usize>| {
        log.lock()
            .expect("no test panics holding it")
            .push(range.clone());
        inner.clone().into_range(range)
    });

    let asks = Asks {
        excerpts: vec![ExcerptAsk {
            start: 900,
            count: 5,
            ..ExcerptAsk::default_for("history")
        }],
        ..Asks::default()
    };
    let cut = excerpt::cut(&mut tree, &asks, excerpt::MAX_EXCERPT_NODES);
    let built: usize = asked
        .lock()
        .expect("no test panics holding it")
        .iter()
        .map(ExactSizeIterator::len)
        .sum();
    assert_eq!(built, 5, "the rows the excerpt sends, no others");
    let list = &cut.collections[0];
    assert_eq!((list.total, list.offset, list.sent), (1_000, 900, 5));
    let sent: Vec<String> = history_rows(&mut tree)
        .expect("the cut keeps the list")
        .built()
        .iter()
        .filter_map(|row| ui::path::key_of(row).map(str::to_owned))
        .collect();
    let expected: Vec<String> = (900..905)
        .map(|index| format!("gone-{}", 999 - index))
        .collect();
    assert_eq!(sent, expected);
}

/// The rows of the history list as the view hands them over.
fn history_rows(
    tree: &mut ui::Primitive<HistoryMsg>,
) -> Option<&mut ui::RowSource<ui::Primitive<HistoryMsg>>> {
    match tree {
        ui::Primitive::VirtualList(list) => Some(&mut list.rows),
        ui::Primitive::Div(div) => div.children.iter_mut().find_map(history_rows),
        _ => None,
    }
}

// =========================================================
// Paste and remove
// =========================================================

/// The views the gadget told of a change since `start`.
fn notified_since(start: usize) -> Vec<String> {
    Fakes::current().notified()[start..]
        .iter()
        .map(|(_, message)| {
            let message: serde_json::Value = serde_json::from_str(message).expect("JSON");
            message["view"].as_str().expect("a view").to_owned()
        })
        .collect()
}

fn dismiss() -> Vec<Effect> {
    Cmd::<Msg>::dismiss().effects()
}

/// An entry of two formats, copied before "banana".
fn old_and_new(db: &SqlHandle) -> String {
    let old = copy(
        db,
        COPIED,
        &[
            content(ClipFormat::Html, b"<b>apple</b>"),
            content(ClipFormat::Text, b"apple"),
        ],
    );
    copy_text(db, COPIED + 1, "banana");
    old
}

fn message(cmd: &Cmd<HistoryMsg>) -> String {
    match &cmd.effects()[..] {
        [Effect::Fail(text)] => text.clone(),
        other => panic!("one message, got {other:?}"),
    }
}

#[test]
fn paste_writes_every_format_back_dismisses_and_moves_the_entry_to_the_front() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    let before = Fakes::current().notified().len();
    let pasted_after = time::now_unix_seconds();

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(cmd.effects(), dismiss());
    let [write] = &Fakes::current().clipboard_writes()[..] else {
        panic!("one write");
    };
    let mut written: Vec<_> = write
        .contents
        .iter()
        .map(|(format, bytes)| (format!("{format:?}"), bytes.clone()))
        .collect();
    written.sort();
    assert_eq!(
        written,
        [
            ("Html".to_owned(), b"<b>apple</b>".to_vec()),
            ("Text".to_owned(), b"apple".to_vec()),
        ]
    );
    assert!(write.marks.own_write && !write.marks.concealed);
    // The session has made the gadget's call for the task by now.
    assert_eq!(found(&db, ""), ["apple", "banana"]);
    let moved_at = number(
        &db,
        "SELECT copied_at FROM clipboard_entries ORDER BY seq DESC LIMIT 1",
    );
    assert!(
        (pasted_after..=time::now_unix_seconds()).contains(&moved_at),
        "{moved_at}"
    );
    assert_eq!(notified_since(before), ["history"]);
}

#[test]
fn paste_without_bring_to_front_keeps_the_order_and_notifies_nobody() {
    let (gadget, db) = started();
    Fakes::current().set_setting("bring_to_front_on_paste", "false");
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    let before = Fakes::current().notified().len();

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(cmd.effects(), dismiss());
    assert_eq!(Fakes::current().clipboard_writes().len(), 1);
    assert_eq!(found(&db, ""), ["banana", "apple"]);
    assert!(notified_since(before).is_empty());
}

#[test]
fn a_paste_whose_entry_cannot_move_still_closes_the_launcher() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    db.execute(
        "CREATE TRIGGER fail_move BEFORE UPDATE OF seq ON clipboard_entries
         BEGIN SELECT RAISE(ABORT, 'injected'); END",
        &[],
    )
    .expect("create the trigger");
    let before = Fakes::current().notified().len();

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(cmd.effects(), dismiss());
    assert_eq!(found(&db, ""), ["banana", "apple"]);
    assert!(notified_since(before).is_empty());
    let warnings = Fakes::current().take_messages(Level::Warn);
    let [warning] = &warnings[..] else {
        panic!("one warning, got {warnings:?}");
    };
    // The task's name in front shows that the move runs after the view's
    // call and not inside it, where it would hold up the closing.
    assert_eq!(
        warning,
        "Could not finish the task `bring-to-front`: bump the timestamp of the entry: \
         execute: execute SQL statement: injected"
    );
}

#[test]
fn a_failed_paste_says_so_and_keeps_the_launcher() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    Fakes::current().fail_sql_after(0, SqlError::Other("injected".to_owned()));

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(
        message(&cmd),
        "Could not copy the entry: load the clipboard entry: injected"
    );
    assert!(Fakes::current().clipboard_writes().is_empty());
}

#[test]
fn a_paste_of_an_entry_that_is_gone_says_so() {
    let (gadget, _db) = started();
    let mut session = open(&gadget, "");

    let cmd = session.send(HistoryMsg::Paste("nope".to_owned()));

    assert_eq!(
        message(&cmd),
        "Could not copy the entry: the history no longer holds it"
    );
    assert!(Fakes::current().clipboard_writes().is_empty());
}

#[test]
fn a_paste_of_an_entry_without_a_content_writes_nothing() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    drop_blob(&db, &history::blob_key(&old, Kind::Html));

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(
        message(&cmd),
        "Could not copy the entry: its HTML content is gone"
    );
    assert!(Fakes::current().clipboard_writes().is_empty());
}

#[test]
fn a_paste_the_clipboard_refuses_says_so_and_moves_nothing() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    Fakes::current().fail_clipboard(true);
    let before = Fakes::current().notified().len();

    let cmd = session.run_slot(&old, Slot::Primary);

    assert_eq!(
        message(&cmd),
        "Could not copy the entry: not faked in this test: \
         clipboard.write (the test switched it to fail)"
    );
    assert_eq!(found(&db, ""), ["banana", "apple"]);
    assert!(notified_since(before).is_empty());
}

#[test]
fn remove_deletes_the_entry_and_tells_the_views() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    let before = Fakes::current().notified().len();

    let cmd = session.run_slot(&old, Slot::Delete);

    assert!(cmd.effects().is_empty(), "{:?}", cmd.effects());
    assert_eq!(titles(session.tree()), ["banana"]);
    assert_eq!(notified_since(before), ["history", "statistics"]);
    assert_eq!(history::entry(&db, &old).expect("loads"), None);
}

#[test]
fn a_failed_remove_says_so() {
    let (gadget, db) = started();
    let old = old_and_new(&db);
    let mut session = open(&gadget, "");
    let before = Fakes::current().notified().len();
    Fakes::current().fail_sql_after(0, SqlError::Other("injected".to_owned()));

    let cmd = session.run_slot(&old, Slot::Delete);

    assert_eq!(
        message(&cmd),
        "Could not remove the entry: delete the clipboard entry: injected"
    );
    assert!(notified_since(before).is_empty());
}

#[test]
fn the_view_listens_to_the_selection() {
    let (gadget, _db) = started();

    let session = open(&gadget, "");

    assert_eq!(session.subscriptions(), [Sub::selection()]);
}
