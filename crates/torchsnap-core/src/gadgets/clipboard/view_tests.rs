// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the history view through core's `ViewHost`, on a database in a
//! temporary directory and with a writer that records the pastes.

use std::sync::Mutex as StdMutex;
use std::sync::atomic::Ordering;

use torchsnap_gadget_ui::ui::{
    Caps, FactValue, ValidKind, ValidNode, ValidPane, ValidView, validate_view,
};
use torchsnap_gadget_ui::{Effect, Icon};

use super::*;
use crate::gadgets::clipboard::formats::CapturedFormat;
use crate::storage::SqlValue;
use crate::views::{ErasedUi, HostView, NativeReply, OpenView, SessionId, UiEvent};

const ONE: SessionId = SessionId(1);

struct QuietClipboard;

impl ClipboardPlatform for QuietClipboard {
    fn is_sensitive(&self) -> bool {
        false
    }

    fn is_self_written(&self) -> bool {
        false
    }

    fn ownership_marker(&self) -> Option<ClipboardContent> {
        None
    }
}

/// The history view over a fresh database, with the pastes it writes and
/// the notifies it sends recorded.
struct Rig {
    host: Arc<ViewHost<HistoryView>>,
    state: Arc<SharedState>,
    cell: StateCell,
    bring_to_front: Arc<AtomicBool>,
    pasted: Arc<StdMutex<Vec<Vec<ClipboardContent>>>>,
    notified: Arc<StdMutex<Vec<String>>>,
    _dir: tempfile::TempDir,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = Arc::new(SharedState::open(dir.path()).expect("a fresh temp dir holds a database"));
    let cell: StateCell = Arc::new(std::sync::Mutex::new(Some(Arc::clone(&state))));
    let bring_to_front = Arc::new(AtomicBool::new(true));
    let pasted: Arc<StdMutex<Vec<Vec<ClipboardContent>>>> = Arc::default();
    let into = Arc::clone(&pasted);
    let host = ClipboardViews::host(
        Arc::clone(&cell),
        Arc::clone(&bring_to_front),
        Arc::new(QuietClipboard),
        Arc::new(move |contents| into.lock().unwrap().push(contents)),
    );
    let notified: Arc<StdMutex<Vec<String>>> = Arc::default();
    let into = Arc::clone(&notified);
    host.bind(Arc::new(move |_session, text| {
        into.lock().unwrap().push(text.to_owned());
    }));
    Rig {
        host,
        state,
        cell,
        bring_to_front,
        pasted,
        notified,
        _dir: dir,
    }
}

impl Rig {
    /// Store an entry of `formats` with its display text, captured at the
    /// pinned `captured_at` so the order does not depend on timing.
    fn store(&self, id: &str, display_text: &str, formats: &[(&str, &[u8])], captured_at: &str) {
        let formats: Vec<CapturedFormat> = formats
            .iter()
            .map(|(format, data)| CapturedFormat {
                format: (*format).to_owned(),
                data: data.to_vec(),
            })
            .collect();
        self.state
            .store_entry(id, display_text, &formats)
            .expect("store a test entry");
        self.state
            .sql
            .execute(
                "UPDATE clipboard_entries SET captured_at = ?2 WHERE id = ?1",
                &[SqlValue::from(id), SqlValue::from(captured_at)],
            )
            .expect("pin captured_at");
    }

    fn store_text(&self, id: &str, text: &str, captured_at: &str) {
        self.store(id, text, &[("text", text.as_bytes())], captured_at);
    }

    fn open(&self, query: &str) -> NativeReply {
        self.host
            .open(
                ONE,
                &OpenView {
                    view: "history".into(),
                    argument: None,
                    query: query.into(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
            )
            .expect("opens")
    }

    fn update(&self, events: &[UiEvent]) -> NativeReply {
        self.host
            .update(ONE, events, &HostView::default())
            .expect("updates")
    }

    fn select(&self, id: &str) -> NativeReply {
        self.update(&[UiEvent::Selected(Some(id.into()))])
    }

    /// The notifies sent so far, emptied, as the lane hands them back.
    fn take_notified(&self) -> Vec<UiEvent> {
        std::mem::take(&mut *self.notified.lock().unwrap())
            .into_iter()
            .map(UiEvent::Message)
            .collect()
    }
}

fn action(message: &HistoryMsg) -> UiEvent {
    UiEvent::Action(serde_json::to_string(message).expect("encodes"))
}

fn changed() -> String {
    r#"{"view":"history","message":"HistoryChanged"}"#.to_owned()
}

/// The tree of `reply` as the host takes it, which must need no repair.
fn valid(reply: &NativeReply) -> ValidView<Icon> {
    let tree = reply.tree.as_ref().expect("a tree");
    let checked = validate_view(tree, &Caps::HOST).expect("the host takes the tree");
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    checked.value
}

fn keys(view: &ValidView<Icon>) -> Vec<String> {
    view.collection()
        .expect("a list")
        .items()
        .iter()
        .map(|slot| slot.item().expect("no inert slot").key().to_owned())
        .collect()
}

/// The content of the detail pane, `None` for the host's placeholder.
fn detail(view: &ValidView<Icon>) -> Option<(String, Vec<String>)> {
    let split = view.split().expect("a split");
    let ValidPane::Detail(detail) = split.second() else {
        panic!("the second pane is the detail");
    };
    let content = detail.content()?;
    let mut lines = Vec::new();
    describe(content, &mut lines);
    Some((detail.for_key().expect("a key").to_owned(), lines))
}

/// One line per leaf of a detail, in tree order.
fn describe(node: &ValidNode<Icon>, lines: &mut Vec<String>) {
    match node.kind() {
        ValidKind::Stack { children, .. } => {
            for child in children {
                describe(child, lines);
            }
        }
        ValidKind::Scroll { child, .. } => describe(child, lines),
        ValidKind::Divider { .. } => lines.push("divider".into()),
        ValidKind::Text { content, .. } => lines.push(format!("text {content}")),
        ValidKind::Code { text, wrap, .. } => lines.push(format!("code wrap={wrap} {text}")),
        ValidKind::Icon { icon, .. } => lines.push(format!("icon {icon:?}")),
        ValidKind::Image { source, alt, .. } => lines.push(format!("image {source:?} {alt:?}")),
        ValidKind::Facts { facts, .. } => {
            for (label, value) in facts {
                match value {
                    FactValue::Text(text) => lines.push(format!("fact {label}: {text}")),
                    FactValue::Time { .. } => lines.push(format!("fact {label}: <time>")),
                }
            }
        }
        other => lines.push(format!("{other:?}")),
    }
}

fn empty_state(view: &ValidView<Icon>) -> (String, Option<String>, Option<Icon>) {
    let empty = view
        .collection()
        .expect("a list")
        .empty()
        .expect("an empty state");
    (
        empty.title().to_owned(),
        empty.description().map(str::to_owned),
        empty.icon().cloned(),
    )
}

fn hero(name: &str) -> Icon {
    Icon::HeroIcon(name.into())
}

// ----- the list -------------------------------------------------------------

#[test]
fn open_lists_the_whole_history_newest_first_as_a_window() {
    let rig = rig();
    // More than the host takes whole, so the list crosses as a window.
    for n in 0..400 {
        rig.store_text(
            &format!("e{n:03}"),
            &format!("entry {n}"),
            &format!(
                "2026-11-01T1{}:{:02}:{:02}.000Z",
                n / 3600,
                n / 60 % 60,
                n % 60
            ),
        );
    }

    let view = valid(&rig.open(""));

    let list = view.collection().expect("a list");
    assert_eq!(list.total(), 400);
    assert_eq!(list.offset(), 0);
    assert_eq!(keys(&view).len(), 50, "the host's first window");
    assert_eq!(keys(&view)[0], "e399");
    assert_eq!(keys(&view)[1], "e398");
    let first = list.items()[0].item().expect("an item");
    assert_eq!(first.title(), "entry 399");
    assert_eq!(first.icon(), Some(&hero("document-text")));
    assert!(matches!(
        first.accessories(),
        [torchsnap_gadget_ui::ui::ValidAccessory::Time {
            unix_seconds: 1_793_527_599
        }]
    ));
    let actions = first.actions();
    let primary = actions.primary.as_ref().expect("a primary action");
    assert_eq!(primary.label.as_deref(), Some("Copy to Clipboard"));
    assert_eq!(
        primary.command,
        serde_json::to_string(&HistoryMsg::Paste("e399".into())).unwrap()
    );
    let delete = actions.delete.as_ref().expect("a delete action");
    assert_eq!(delete.label.as_deref(), Some("Remove"));
    assert!(!delete.destructive, "removing one entry asks nothing");
    assert_eq!(
        delete.command,
        serde_json::to_string(&HistoryMsg::Delete("e399".into())).unwrap()
    );
}

#[test]
fn each_format_has_its_icon() {
    let rig = rig();
    rig.store("text", "t", &[("text", b"t")], "2026-11-01T10:00:05.000Z");
    rig.store(
        "image",
        "Image (1×1)",
        &[("image", b"png")],
        "2026-11-01T10:00:04.000Z",
    );
    rig.store(
        "files",
        "a.txt",
        &[("files", br#"["/tmp/a.txt"]"#)],
        "2026-11-01T10:00:03.000Z",
    );
    rig.store(
        "html",
        "",
        &[("html", b"<b>x</b>")],
        "2026-11-01T10:00:02.000Z",
    );
    rig.store(
        "rtf",
        "",
        &[("rtf", b"{\\rtf1 x}")],
        "2026-11-01T10:00:01.000Z",
    );

    let view = valid(&rig.open(""));

    let icons: Vec<Option<Icon>> = view
        .collection()
        .expect("a list")
        .items()
        .iter()
        .map(|slot| slot.item().and_then(|item| item.icon().cloned()))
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
    let rig = rig();
    rig.store_text("old", "apple pie", "2026-11-01T10:00:00.000Z");
    rig.store_text("mid", "banana", "2026-11-01T11:00:00.000Z");
    rig.store_text("new", "apple juice", "2026-11-01T12:00:00.000Z");

    assert_eq!(keys(&valid(&rig.open("apple"))), ["new", "old"]);

    let narrowed = rig.update(&[UiEvent::Query("banana".into())]);
    assert_eq!(keys(&valid(&narrowed)), ["mid"]);
    let cleared = rig.update(&[UiEvent::Query("  ".into())]);
    assert_eq!(keys(&valid(&cleared)), ["new", "mid", "old"]);
}

#[test]
fn an_empty_history_and_a_query_without_match_say_so() {
    let rig = rig();
    let opened = valid(&rig.open(""));
    assert_eq!(
        empty_state(&opened),
        (
            "Clipboard history is empty".into(),
            Some("Copied text, images and files show up here".into()),
            Some(hero("clipboard-document-list")),
        )
    );

    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    let unmatched = rig.update(&[UiEvent::Query("cherry".into())]);
    assert_eq!(
        empty_state(&valid(&unmatched)),
        (
            "No matches found".into(),
            None,
            Some(hero("clipboard-document-list")),
        )
    );
}

#[test]
fn a_failed_search_says_so_with_its_error() {
    let rig = rig();
    rig.state
        .sql
        .execute("DROP TABLE clipboard_display", &[])
        .expect("drop the table");

    let (title, description, icon) = empty_state(&valid(&rig.open("")));

    assert_eq!(title, "Search failed");
    assert!(
        description
            .as_deref()
            .is_some_and(|text| text.contains("no such table")),
        "{description:?}"
    );
    assert_eq!(icon, Some(hero("exclamation-triangle")));
}

// ----- the detail -----------------------------------------------------------

#[test]
fn a_text_entry_shows_its_whole_text_wrapped_and_its_facts() {
    let rig = rig();
    let long = "a line that is longer than the forty characters of the list\nand a second";
    rig.store_text("e1", long, "2026-11-01T10:00:00.000Z");
    let opened = valid(&rig.open(""));
    assert_eq!(
        detail(&opened),
        None,
        "the placeholder until the selection rests"
    );

    let (key, lines) = detail(&valid(&rig.select("e1"))).expect("a detail");

    assert_eq!(key, "e1");
    assert_eq!(
        lines,
        [
            format!("code wrap=true {long}"),
            "divider".into(),
            "fact Type: Text".into(),
            "fact Copied: <time>".into(),
        ]
    );
}

#[test]
fn no_selection_and_a_gone_entry_show_no_detail() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    rig.select("e1");

    let none = rig.update(&[UiEvent::Selected(None)]);
    assert_eq!(detail(&valid(&none)), None);
    let gone = rig.select("nope");
    assert!(gone.tree.is_none(), "the tree did not change");
}

#[test]
fn a_files_entry_lists_its_files_by_name_and_folder() {
    let rig = rig();
    rig.store(
        "one",
        "a.txt",
        &[("files", br#"["/tmp/x/a.txt"]"#)],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store(
        "two",
        "2 files: a.txt, b.txt",
        &[("files", br#"["/tmp/x/a.txt","/tmp/y/b.txt"]"#)],
        "2026-11-01T10:00:01.000Z",
    );
    rig.open("");

    let (_, one) = detail(&valid(&rig.select("one"))).expect("a detail");
    assert_eq!(
        one,
        [
            format!("icon Some({:?})", hero("document-duplicate")),
            "text 1 file".into(),
            "fact a.txt: /tmp/x".into(),
            "divider".into(),
            "fact Type: Files".into(),
            "fact Copied: <time>".into(),
        ]
    );
    let (_, two) = detail(&valid(&rig.select("two"))).expect("a detail");
    assert_eq!(
        two[1..4],
        [
            "text 2 files".to_owned(),
            "fact a.txt: /tmp/x".into(),
            "fact b.txt: /tmp/y".into(),
        ]
    );
}

#[test]
fn a_files_entry_lists_at_most_64_files_and_counts_the_rest() {
    let rig = rig();
    let paths: Vec<String> = (0..70).map(|n| format!("/tmp/f{n}.txt")).collect();
    let json = serde_json::to_vec(&paths).expect("encodes");
    rig.store(
        "many",
        "70 files",
        &[("files", &json)],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    // `valid` fails on the host's `FactsCut` diagnostic.
    let (_, lines) = detail(&valid(&rig.select("many"))).expect("a detail");

    assert_eq!(lines[1], "text 70 files");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.starts_with("fact f"))
            .count(),
        64
    );
    assert!(
        lines.contains(&"text and 6 more files".to_owned()),
        "{lines:?}"
    );

    let paths: Vec<String> = (0..65).map(|n| format!("/tmp/f{n}.txt")).collect();
    let json = serde_json::to_vec(&paths).expect("encodes");
    rig.store(
        "one-more",
        "65 files",
        &[("files", &json)],
        "2026-11-01T10:00:01.000Z",
    );
    let (_, lines) = detail(&valid(&rig.select("one-more"))).expect("a detail");
    assert!(
        lines.contains(&"text and 1 more file".to_owned()),
        "{lines:?}"
    );
}

#[test]
fn a_markup_only_entry_shows_its_markup_as_code() {
    let rig = rig();
    rig.store(
        "html",
        "",
        &[("html", b"<b>bold</b>")],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store(
        "rtf",
        "",
        &[("rtf", b"{\\rtf1 plain}")],
        "2026-11-01T10:00:01.000Z",
    );
    let titles: Vec<String> = valid(&rig.open(""))
        .collection()
        .expect("a list")
        .items()
        .iter()
        .map(|slot| slot.item().expect("an item").title().to_owned())
        .collect();
    assert_eq!(titles, ["Rich Text", "HTML"], "listed by their format");

    let (_, html) = detail(&valid(&rig.select("html"))).expect("a detail");
    assert_eq!(html[0], "code wrap=true <b>bold</b>");
    assert_eq!(html[2], "fact Type: HTML");
    let (_, rtf) = detail(&valid(&rig.select("rtf"))).expect("a detail");
    assert_eq!(rtf[0], "code wrap=true {\\rtf1 plain}");
    assert_eq!(rtf[2], "fact Type: Rich Text");
}

#[test]
fn long_markup_is_cut_to_the_block_text_the_host_takes() {
    let rig = rig();
    let markup = "x".repeat(130_000);
    rig.store(
        "html",
        "",
        &[("html", markup.as_bytes())],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    // `valid` fails on the host's cut diagnostic.
    let (_, lines) = detail(&valid(&rig.select("html"))).expect("a detail");

    assert_eq!(lines[0].len(), "code wrap=true ".len() + 128_000);
}

#[test]
fn an_image_entry_has_no_preview_yet() {
    let rig = rig();
    rig.store(
        "img",
        "Image (3×2)",
        &[("image", b"not decoded here")],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    let (_, lines) = detail(&valid(&rig.select("img"))).expect("a detail");

    assert_eq!(lines[0], "text No preview");
    assert_eq!(lines[2], "fact Type: Image");
}

// ----- the actions ----------------------------------------------------------

#[test]
fn paste_writes_the_entry_back_brings_it_to_the_front_and_dismisses() {
    let rig = rig();
    rig.store_text("old", "apple", "2026-11-01T10:00:00.000Z");
    rig.store_text("new", "banana", "2026-11-01T11:00:00.000Z");
    rig.open("");

    let reply = rig.update(&[action(&HistoryMsg::Paste("old".into()))]);

    assert_eq!(reply.effects, [Effect::Dismiss]);
    let pasted = std::mem::take(&mut *rig.pasted.lock().unwrap());
    assert_eq!(pasted.len(), 1);
    assert!(
        matches!(&pasted[0][..], [ClipboardContent::Text(text)] if text == "apple"),
        "{:?}",
        pasted[0].len()
    );
    let notified = rig.take_notified();
    assert_eq!(notified, [UiEvent::Message(changed())]);
    assert_eq!(keys(&valid(&rig.update(&notified))), ["old", "new"]);
}

#[test]
fn paste_without_bring_to_front_keeps_the_order_and_notifies_nobody() {
    let rig = rig();
    rig.bring_to_front.store(false, Ordering::Relaxed);
    rig.store_text("old", "apple", "2026-11-01T10:00:00.000Z");
    rig.store_text("new", "banana", "2026-11-01T11:00:00.000Z");
    rig.open("");

    let reply = rig.update(&[action(&HistoryMsg::Paste("old".into()))]);

    assert_eq!(reply.effects, [Effect::Dismiss]);
    assert_eq!(rig.pasted.lock().unwrap().len(), 1);
    assert!(rig.take_notified().is_empty());
    assert_eq!(
        rig.state.search_history(None).expect("history")[0].id,
        "new"
    );
}

#[test]
fn a_failed_paste_says_so_and_keeps_the_launcher() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    rig.state
        .sql
        .execute("DROP TABLE clipboard_content", &[])
        .expect("drop the table");

    let reply = rig.update(&[action(&HistoryMsg::Paste("e1".into()))]);

    let [Effect::ShowMessage(text)] = &reply.effects[..] else {
        panic!("one message, got {:?}", reply.effects);
    };
    assert!(text.starts_with("Copying the entry failed: "), "{text}");
    assert!(rig.pasted.lock().unwrap().is_empty());
}

#[test]
fn delete_removes_the_entry_and_tells_the_other_sessions() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.store_text("e2", "banana", "2026-11-01T11:00:00.000Z");
    rig.open("");

    let reply = rig.update(&[action(&HistoryMsg::Delete("e2".into()))]);

    assert_eq!(keys(&valid(&reply)), ["e1"]);
    assert_eq!(rig.take_notified(), [UiEvent::Message(changed())]);
    assert!(rig.state.load_full_entry("e2").expect("reads").is_none());
}

#[test]
fn a_failed_delete_says_so() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    rig.state
        .sql
        .execute("DROP TABLE clipboard_content", &[])
        .expect("drop the table");

    let reply = rig.update(&[action(&HistoryMsg::Delete("e1".into()))]);

    let [Effect::ShowMessage(text)] = &reply.effects[..] else {
        panic!("one message, got {:?}", reply.effects);
    };
    assert!(text.starts_with("Removing the entry failed: "), "{text}");
}

#[test]
fn a_change_of_the_history_reloads_and_an_unchanged_one_sends_no_tree() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");

    let same = rig.update(&[UiEvent::Message(changed())]);
    assert!(same.tree.is_none());

    rig.store_text("e2", "banana", "2026-11-01T11:00:00.000Z");
    let grown = rig.update(&[UiEvent::Message(changed())]);
    assert_eq!(keys(&valid(&grown)), ["e2", "e1"]);
}

#[test]
fn the_view_listens_to_the_selection() {
    let rig = rig();
    let opened = rig.open("");
    assert_eq!(
        opened.subscriptions,
        [crate::views::ViewSubscription::Selection]
    );
}

// ----- a gadget that is not enabled -----------------------------------------

#[test]
fn a_view_of_a_gadget_that_is_not_enabled_does_not_open_and_its_actions_fail() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    rig.cell.lock().unwrap().take();

    let reply = rig.update(&[action(&HistoryMsg::Paste("e1".into()))]);
    let [Effect::ShowMessage(text)] = &reply.effects[..] else {
        panic!("one message, got {:?}", reply.effects);
    };
    assert_eq!(
        text,
        "Copying the entry failed: clipboard gadget is not enabled"
    );
    let reloaded = rig.update(&[UiEvent::Message(changed())]);
    assert_eq!(empty_state(&valid(&reloaded)).0, "Search failed");

    let refused = rig.host.open(
        SessionId(2),
        &OpenView {
            view: "history".into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        },
    );
    assert_eq!(
        refused.err().as_deref(),
        Some("clipboard gadget is not enabled")
    );
}

// ----- the helpers ----------------------------------------------------------

#[test]
fn a_capture_time_reads_as_unix_seconds_and_a_bad_one_as_none() {
    assert_eq!(
        unix_seconds("2026-11-01T10:00:00.000Z"),
        Some(1_793_527_200)
    );
    assert_eq!(
        unix_seconds("2026-11-01T10:00:00.123Z"),
        Some(1_793_527_200)
    );
    assert_eq!(unix_seconds("yesterday"), None);
}

#[test]
fn an_entry_with_a_bad_capture_time_has_no_time() {
    let rig = rig();
    rig.store_text("e1", "apple", "not a time");

    let view = valid(&rig.open(""));
    let item = view.collection().expect("a list").items()[0]
        .item()
        .expect("an item")
        .clone();
    assert!(item.accessories().is_empty());
    let (_, lines) = detail(&valid(&rig.select("e1"))).expect("a detail");
    assert!(
        !lines.iter().any(|line| line.starts_with("fact Copied")),
        "{lines:?}"
    );
}
