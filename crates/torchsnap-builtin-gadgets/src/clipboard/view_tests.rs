// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests of the history view through core's `ViewHost`, on a database in a
//! temporary directory and with a writer that records the pastes.

use std::sync::Mutex as StdMutex;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use torchsnap_gadget_ui::Effect;
use torchsnap_gadget_ui_host::model::Caps;
use torchsnap_gadget_ui_host::{FromWire as _, Root};
use torchsnap_ui_kit::primitives::{Alt, ImageSource};
use torchsnap_ui_kit::tokens::{Color, Family};
use torchsnap_ui_kit::{Icon, Primitive};

use super::*;
use crate::clipboard::formats::CapturedFormat;
use crate::clipboard::preview::{Deadline, Decode, Previews, read_preview};
use crate::clipboard::schema::ID;
use torchsnap_gadget_services::host_api::views::{
    ErasedUi, HostView, NativeReply, OpenView, SessionId, UiEvent,
};
use torchsnap_gadget_services::images::image_pool::{DecodeSource, ImagePool};
use torchsnap_storage::SqlValue;

const ONE: SessionId = SessionId(1);

/// A platform that marks what it writes, as the macOS one does.
struct MarkingClipboard;

impl ClipboardPlatform for MarkingClipboard {
    fn is_sensitive(&self) -> bool {
        false
    }

    fn is_self_written(&self) -> bool {
        false
    }

    fn ownership_marker_type(&self) -> Option<&str> {
        Some("test.marker")
    }
}

struct QuietClipboard;

impl ClipboardPlatform for QuietClipboard {
    fn is_sensitive(&self) -> bool {
        false
    }

    fn is_self_written(&self) -> bool {
        false
    }

    fn ownership_marker_type(&self) -> Option<&str> {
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
    notified: StdMutex<mpsc::Receiver<String>>,
    book: Arc<PreviewBook>,
    pool: &'static ImagePool,
    _dir: tempfile::TempDir,
}

/// A pool of one thread of the test's own, so a held job cannot reach
/// another test.
fn private_pool() -> &'static ImagePool {
    Box::leak(Box::new(ImagePool::new(1)))
}

fn never() -> Deadline {
    Arc::new(|| Box::pin(std::future::pending()))
}

/// The view with the bounded decode, whose previews are never given up.
fn rig() -> Rig {
    rig_with(Arc::new(read_preview), never())
}

fn rig_with(decode: Decode, deadline: Deadline) -> Rig {
    rig_on(decode, deadline, Arc::new(QuietClipboard))
}

fn rig_on(decode: Decode, deadline: Deadline, platform: Arc<dyn ClipboardPlatform>) -> Rig {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = Arc::new(SharedState::open(dir.path()).expect("a fresh temp dir holds a database"));
    let cell: StateCell = Arc::new(std::sync::Mutex::new(Some(Arc::clone(&state))));
    let bring_to_front = Arc::new(AtomicBool::new(true));
    let pasted: Arc<StdMutex<Vec<Vec<ClipboardContent>>>> = Arc::default();
    let into = Arc::clone(&pasted);
    let pool = private_pool();
    let book = Arc::new(PreviewBook::default());
    let host = ClipboardViews::host(
        Arc::clone(&cell),
        Arc::clone(&bring_to_front),
        platform,
        Arc::new(move |contents| into.lock().unwrap().push(contents)),
        Previews::new(pool, decode, deadline),
        Arc::clone(&book),
    );
    let (sender, notified) = mpsc::channel();
    let sender = StdMutex::new(sender);
    host.bind(Arc::new(move |_session, text| {
        torchsnap_base::best_effort::discard(
            sender.lock().unwrap().send(text.to_owned()),
            "a finished test stops listening",
        );
    }));
    Rig {
        host,
        state,
        cell,
        bring_to_front,
        pasted,
        notified: StdMutex::new(notified),
        book,
        pool,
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
                    surface: Default::default(),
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
        self.update(&[UiEvent::Selected(Some(
            torchsnap_gadget_ui::Selection::new("history", id),
        ))])
    }

    /// The notifies sent so far, emptied, as the lane hands them back.
    fn take_notified(&self) -> Vec<UiEvent> {
        self.notified
            .lock()
            .unwrap()
            .try_iter()
            .map(UiEvent::Message)
            .collect()
    }

    /// The next notify, as the lane hands it back, waited for at most ten
    /// seconds.
    fn next_notified(&self) -> UiEvent {
        UiEvent::Message(
            self.notified
                .lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(10))
                .expect("a notify comes"),
        )
    }
}

/// The request that opens the history without a query.
fn rig_request() -> OpenView {
    OpenView {
        surface: Default::default(),
        view: "history".into(),
        argument: None,
        query: String::new(),
        stamp: None,
        rebuild: false,
        remembered: None,
    }
}

fn action(message: &HistoryMsg) -> UiEvent {
    UiEvent::Action(serde_json::to_string(message).expect("encodes"))
}

fn changed() -> String {
    r#"{"view":"history","message":"HistoryChanged"}"#.to_owned()
}

/// A tree as the host decodes it.
type Tree = Primitive<String>;

/// The tree of `reply` as the host takes it.
fn valid(reply: &NativeReply) -> Tree {
    let tree = reply.tree.as_ref().expect("a tree");
    Tree::from_wire(tree, Root::View, &Caps::HOST)
        .unwrap_or_else(|refusal| panic!("the host refuses the tree: {refusal}"))
}

/// Whether the host is left with no detail by `reply`: it sent a tree
/// without one, or no new tree because the last one had none either.
fn sends_no_detail(reply: &NativeReply) -> bool {
    reply
        .tree
        .as_ref()
        .is_none_or(|_| detail(&valid(reply)).is_none())
}

/// The history list of a tree.
fn list(view: &Tree) -> &torchsnap_ui_kit::primitives::VirtualListProps<Tree> {
    fn find(node: &Tree) -> Option<&torchsnap_ui_kit::primitives::VirtualListProps<Tree>> {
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
    actions: torchsnap_ui_kit::Actions<String>,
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

/// The parts of the detail the view sends: its root, its scroll area, the
/// padded content inside it, and the footer under it. `None` while the pane
/// shows the placeholder.
struct DetailParts<'t> {
    root: &'t primitives::DivProps<Tree>,
    area: &'t primitives::DivProps<Tree>,
    content: &'t primitives::DivProps<Tree>,
    footer: &'t primitives::DivProps<Tree>,
}

fn detail_parts(view: &Tree) -> Option<DetailParts<'_>> {
    let Primitive::Div(row) = view else {
        panic!("a list with detail, got {view:?}");
    };
    let Primitive::Div(pane) = &row.children[1] else {
        panic!("the second pane is the detail");
    };
    // The placeholder, an animation, stands where the detail would.
    let Primitive::Div(shown) = &pane.children[0] else {
        return None;
    };
    let [Primitive::Div(area), Primitive::Div(footer)] = &shown.children[..] else {
        panic!(
            "the detail is its scroll area above its footer, got {:?}",
            shown.children
        );
    };
    let [Primitive::Div(content)] = &area.children[..] else {
        panic!(
            "the scroll area holds the padded content, got {:?}",
            area.children
        );
    };
    Some(DetailParts {
        root: shown,
        area,
        content,
        footer,
    })
}

/// The key of the detail and one line per thing it shows, in tree order:
/// its content, then the divider and its facts. `None` for the placeholder.
fn detail(view: &Tree) -> Option<(String, Vec<String>)> {
    let DetailParts {
        area,
        content,
        footer,
        ..
    } = detail_parts(view)?;
    assert!(
        area.scrolled_by_search_field,
        "the content scrolls from the field"
    );
    let mut lines = Vec::new();
    for child in &content.children {
        describe(child, &mut lines);
    }
    let [Primitive::Div(_divider), facts] = &footer.children[..] else {
        panic!(
            "the footer is a divider above the facts, got {:?}",
            footer.children
        );
    };
    lines.push("divider".into());
    describe(facts, &mut lines);
    Some((area.key.clone().expect("a key"), lines))
}

/// The box around the detail's image.
fn image_box(view: &Tree) -> &primitives::DivProps<Tree> {
    let content = detail_parts(view).expect("a detail").content;
    let Some(Primitive::Div(frame)) = content.children.first() else {
        panic!("the image box is the first of the content");
    };
    frame
}

/// `node` without the divs that wrap it alone.
fn unwrapped(node: &Tree) -> &Tree {
    match node {
        Primitive::Div(div) if div.children.len() == 1 => unwrapped(&div.children[0]),
        other => other,
    }
}

/// A fact as `facts` lays it out: its label in secondary text beside or
/// over its value.
fn fact_of(node: &Tree) -> Option<(String, String)> {
    let Primitive::Div(div) = node else {
        return None;
    };
    let [label, value] = &div.children[..] else {
        return None;
    };
    let Primitive::Text(label) = unwrapped(label) else {
        return None;
    };
    if label.color != Color::TextSecondary {
        return None;
    }
    let value = match unwrapped(value) {
        Primitive::Text(text) => text.text.as_str().to_owned(),
        Primitive::Time(_) => "<time>".to_owned(),
        _ => return None,
    };
    Some((label.text.as_str().to_owned(), value))
}

/// The facts of `facts` laid out as rows: a column of labels beside a
/// column of values.
fn row_facts_of(node: &Tree) -> Option<Vec<(String, String)>> {
    let Primitive::Div(div) = node else {
        return None;
    };
    let [Primitive::Div(labels), Primitive::Div(values)] = &div.children[..] else {
        return None;
    };
    if labels.children.len() != values.children.len() {
        return None;
    }
    labels
        .children
        .iter()
        .zip(&values.children)
        .map(|(label, value)| {
            let Primitive::Text(label) = unwrapped(label) else {
                return None;
            };
            if label.color != Color::TextSecondary {
                return None;
            }
            let value = match unwrapped(value) {
                Primitive::Text(text) => text.text.as_str().to_owned(),
                Primitive::Time(_) => "<time>".to_owned(),
                _ => return None,
            };
            Some((label.text.as_str().to_owned(), value))
        })
        .collect()
}

/// One line per leaf of a detail, in tree order.
fn describe(node: &Tree, lines: &mut Vec<String>) {
    if let Some(facts) = row_facts_of(node) {
        for (label, value) in facts {
            lines.push(format!("fact {label}: {value}"));
        }
        return;
    }
    if let Some((label, value)) = fact_of(node) {
        lines.push(format!("fact {label}: {value}"));
        return;
    }
    match node {
        Primitive::Div(div) => {
            for child in &div.children {
                describe(child, lines);
            }
        }
        Primitive::Text(text) if text.family == Family::Mono => {
            lines.push(format!("code wrap={} {}", text.wrap, text.text.as_str()));
        }
        Primitive::Text(text) => lines.push(format!("text {}", text.text.as_str())),
        Primitive::Icon(icon) => lines.push(format!("icon {:?}", icon.icon)),
        Primitive::Image(image) => {
            let ImageSource::Key(key) = &image.source else {
                panic!("a preview by key, got {:?}", image.source);
            };
            let alt = match &image.alt {
                Alt::Text(alt) => alt.as_str().to_owned(),
                Alt::Decorative => String::new(),
            };
            lines.push(format!("image {key} {alt:?}"));
        }
        other => lines.push(format!("{other:?}")),
    }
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
    Icon::HeroIcon(name.into())
}

// ----- the list -------------------------------------------------------------

#[test]
fn open_lists_the_whole_history_newest_first_as_an_excerpt() {
    let rig = rig();
    // More rows than the first excerpt holds.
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

    assert_eq!((list(&view).total, list(&view).offset), (400, 0));
    // With no ask from the host the first excerpt takes the rows the node
    // budget holds.
    let row_nodes = list(&view).rows.built()[0].node_count();
    let budget = torchsnap_gadget_ui::excerpt::MAX_EXCERPT_NODES as usize;
    assert_eq!(
        keys(&view).len(),
        (budget / row_nodes).min(torchsnap_gadget_ui::excerpt::MAX_EXCERPT_ITEMS as usize),
        "the first excerpt fills the node budget"
    );
    assert!(keys(&view).len() < 400, "and is shorter than the history");
    assert_eq!(keys(&view)[0], "e399");
    assert_eq!(keys(&view)[1], "e398");
    let first = rows(&view).swap_remove(0);
    assert_eq!(first.title, "entry 399");
    assert_eq!(first.icon, Some(hero("document-text")));
    assert_eq!(first.time, Some(1_793_527_599));
    let actions = &first.actions;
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
fn a_history_row_is_compact_with_its_copy_time_under_its_title() {
    use torchsnap_ui_kit::Size;
    use torchsnap_ui_kit::tokens::{TextSize, TimeStyle};
    let rig = rig();
    rig.store_text("e1", "cargo test", "2026-11-01T10:00:00.000Z");

    let view = valid(&rig.open(""));

    assert_eq!(list(&view).row_height, 44.0);
    let Primitive::Actionable(actionable) = &list(&view).rows.built()[0] else {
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

    let icons: Vec<Option<Icon>> = rows(&view).into_iter().map(|row| row.icon).collect();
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

/// A launcher view is as tall as its content unless its root asks for
/// all of the area (ADR 71); the history takes all of it, whatever it
/// holds.
#[test]
fn the_history_asks_for_the_whole_height_of_the_launchers_view_area() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");

    let view = valid(&rig.open(""));

    let Tree::Div(root) = &view else {
        panic!("the history is a list with detail, a div");
    };
    assert_eq!(root.sizing.min.height, ui::Size::Fraction(1.0));
}

#[test]
fn the_detail_fills_the_panes_height_and_leaves_the_overflow_to_its_scroll_area() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    let view = valid(&rig.select("e1"));

    let root = detail_parts(&view).expect("a detail").root;

    assert_eq!(
        root.sizing.grow, 1.0,
        "the facts stand at the pane's bottom"
    );
    assert_eq!(
        root.sizing.min.height,
        ui::Size::Points(0.0),
        "the pane holds the detail to its height, so the scroll area scrolls"
    );
}

#[test]
fn the_facts_stand_under_the_scroll_area_out_of_its_scrolling() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    let view = valid(&rig.select("e1"));

    let parts = detail_parts(&view).expect("a detail");

    assert_eq!(
        parts.area.key.as_deref(),
        Some("e1"),
        "a new entry starts at the top"
    );
    assert!(parts.area.scrolled_by_search_field);
    assert_eq!(
        parts.area.sizing.grow, 1.0,
        "the content takes the free height"
    );
    assert!(
        !parts.footer.overflow.scrolls(),
        "the footer does not scroll"
    );
    assert_eq!(parts.footer.sizing.grow, 0.0, "the footer keeps its height");
    let points = |left, right, top, bottom| ui::Edges {
        top: ui::Space::Points(top),
        right: ui::Space::Points(right),
        bottom: ui::Space::Points(bottom),
        left: ui::Space::Points(left),
    };
    assert_eq!(parts.content.layout.padding, points(16.0, 16.0, 16.0, 0.0));
    assert_eq!(parts.content.layout.gap, ui::Space::Points(12.0));
    assert_eq!(parts.footer.layout.padding, points(16.0, 16.0, 12.0, 16.0));
    assert_eq!(parts.footer.layout.gap, ui::Space::Points(12.0));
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
            format!("icon {:?}", hero("document-duplicate")),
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
    assert_eq!(
        titles(&valid(&rig.open(""))),
        ["Rich Text", "HTML"],
        "listed by their format"
    );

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

    let (_, lines) = detail(&valid(&rig.select("html"))).expect("a detail");

    assert_eq!(lines[0].len(), "code wrap=true ".len() + 128_000);
}

// ----- the image preview ----------------------------------------------------

/// A PNG of `width` x `height`, as the watcher stores a copied image.
fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(width, height, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 64])
    }));
    let mut png = Vec::new();
    image
        .write_to(std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode");
    png
}

/// A decode that waits until the test drops the returned sender, then
/// decodes, counting its runs.
fn held_decode() -> (
    mpsc::Sender<()>,
    Arc<std::sync::atomic::AtomicUsize>,
    Decode,
) {
    let (release, runs, decode, _started) = announced_held_decode();
    (release, runs, decode)
}

/// [`held_decode`], with a receiver that hears each decode start.
fn announced_held_decode() -> (
    mpsc::Sender<()>,
    Arc<std::sync::atomic::AtomicUsize>,
    Decode,
    mpsc::Receiver<()>,
) {
    let (release, held) = mpsc::channel::<()>();
    let held = StdMutex::new(held);
    let (start, started) = mpsc::channel::<()>();
    let start = StdMutex::new(start);
    let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    let decode: Decode = Arc::new(move |path| {
        counted.fetch_add(1, Ordering::SeqCst);
        torchsnap_base::best_effort::discard(
            start.lock().unwrap().send(()),
            "the test may not listen",
        );
        torchsnap_base::best_effort::discard(held.lock().unwrap().recv(), "the test ends the hold");
        read_preview(path)
    });
    (release, runs, decode, started)
}

#[test]
fn an_image_entry_shows_its_preview_once_the_pool_made_it() {
    let (release, runs, decode) = held_decode();
    let rig = rig_with(decode, never());
    // Below the preview size: the view shows what the pool made, and
    // `preview_tests` covers the scaling.
    rig.store(
        "img",
        "Image (800×450)",
        &[("image", &png(800, 450))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    // While the picture is made the view sends no detail, and the pane
    // shows the detail placeholder.
    assert!(
        sends_no_detail(&rig.select("img")),
        "a detail while the preview is pending"
    );

    drop(release);
    let ready = rig.update(&[rig.next_notified()]);

    let (_, lines) = detail(&valid(&ready)).expect("a detail");
    assert_eq!(
        lines,
        [
            "image clip-img \"Copied image\"".to_owned(),
            "divider".into(),
            "fact Type: Image".into(),
            "fact Copied: <time>".into(),
            "fact Size: 800 × 450".into(),
        ]
    );
    let (key, bytes) = &ready.images[0];
    assert_eq!(key, "clip-img");
    let preview = image::load_from_memory(bytes).expect("a PNG");
    assert_eq!((preview.width(), preview.height()), (800, 450));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn an_image_takes_the_full_width_at_its_own_aspect_and_shows_whole() {
    let rig = rig();
    rig.store(
        "img",
        "Image (800×450)",
        &[("image", &png(800, 450))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    rig.select("img");
    let view = valid(&rig.update(&[rig.next_notified()]));

    let frame = image_box(&view);

    assert_eq!(frame.sizing.size.width, ui::Size::Fraction(1.0));
    assert_eq!(
        frame.sizing.max.width,
        ui::Size::Auto,
        "no cap on the width"
    );
    assert_eq!(frame.sizing.aspect, Some(800.0 / 450.0));
    let [Primitive::Image(image)] = &frame.children[..] else {
        panic!("the box holds the image, got {:?}", frame.children);
    };
    assert_eq!(image.fit, ui::tokens::ImageFit::Contain);
    assert!(
        !frame.overflow.scrolls(),
        "the content's scroll area scrolls a tall image"
    );
}

#[test]
fn a_tall_image_past_the_narrowest_aspect_a_box_takes_fits_whole_into_it() {
    let rig = rig();
    rig.store(
        "img",
        "Image (40×400)",
        &[("image", &png(40, 400))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    rig.select("img");
    let view = valid(&rig.update(&[rig.next_notified()]));

    let frame = image_box(&view);

    assert_eq!(
        frame.sizing.aspect,
        Some(*torchsnap_ui_kit::check::ASPECT.start())
    );
    let [Primitive::Image(image)] = &frame.children[..] else {
        panic!("the box holds the image, got {:?}", frame.children);
    };
    assert_eq!(image.fit, ui::tokens::ImageFit::Contain);
}

#[test]
fn an_image_selected_again_shows_its_preview_without_a_second_decode() {
    let rig = rig();
    rig.store(
        "img",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store_text("text", "apple", "2026-11-01T11:00:00.000Z");
    rig.open("");
    rig.select("img");
    rig.update(&[rig.next_notified()]);
    rig.select("text");

    let again = rig.select("img");

    let (_, lines) = detail(&valid(&again)).expect("a detail");
    assert!(lines[0].starts_with("image clip-img"), "{lines:?}");
    assert!(rig.take_notified().is_empty(), "no second decode");
}

#[test]
fn a_preview_reaches_only_the_session_that_waits_for_it() {
    let (release, _, decode) = held_decode();
    let rig = rig_with(decode, never());
    rig.store(
        "img",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store_text("text", "apple", "2026-11-01T11:00:00.000Z");
    rig.open("");
    let two = SessionId(2);
    rig.host
        .open(two, &rig_request())
        .expect("a second session opens");
    rig.host
        .update(
            two,
            &[UiEvent::Selected(Some(
                torchsnap_gadget_ui::Selection::new("history", "text"),
            ))],
            &HostView::default(),
        )
        .expect("updates");
    rig.select("img");

    drop(release);
    let ready = rig.next_notified();

    let other = rig
        .host
        .update(two, std::slice::from_ref(&ready), &HostView::default())
        .expect("updates");
    assert!(other.tree.is_none(), "the other session keeps its detail");
    let (_, lines) = detail(&valid(&rig.update(&[ready]))).expect("a detail");
    assert!(lines[0].starts_with("image clip-img"), "{lines:?}");
}

#[test]
fn moving_on_or_closing_gives_up_the_preview_a_detail_waited_for() {
    let (release, _, decode) = held_decode();
    let rig = rig_with(decode, never());
    rig.store(
        "img",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store_text("text", "apple", "2026-11-01T11:00:00.000Z");
    rig.open("");

    rig.select("img");
    assert_eq!(rig.book.waiting_count(), 1);
    let (_, text) = detail(&valid(&rig.select("text"))).expect("a detail");
    assert_eq!(text[0], "code wrap=true apple");
    assert_eq!(
        rig.book.waiting_count(),
        0,
        "moving on gives the preview up"
    );

    rig.select("img");
    assert_eq!(rig.book.waiting_count(), 1);
    rig.host.close(ONE);
    assert_eq!(rig.book.waiting_count(), 0, "closing gives the preview up");
    drop(release);
}

#[test]
fn an_image_that_cannot_be_decoded_has_no_preview() {
    let rig = rig();
    rig.store(
        "img",
        "Image (3×2)",
        &[("image", b"not a picture")],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    assert!(
        sends_no_detail(&rig.select("img")),
        "a detail while the preview is pending"
    );

    let (_, lines) = detail(&valid(&rig.update(&[rig.next_notified()]))).expect("a detail");

    assert_eq!(lines[0], "text No preview");
    assert!(
        !lines.iter().any(|line| line.starts_with("fact Size")),
        "{lines:?}"
    );
}

#[test]
fn previews_past_the_deadline_end_without_a_picture_and_a_queued_one_too() {
    let (release, runs, decode, started) = announced_held_decode();
    let (fire, armed) = tokio::sync::watch::channel(false);
    let deadline: Deadline = Arc::new(move || {
        let mut armed = armed.clone();
        Box::pin(async move {
            torchsnap_base::best_effort::discard(
                armed.wait_for(|fired| *fired).await,
                "never dropped",
            );
        })
    });
    let rig = rig_with(decode, deadline);
    rig.store(
        "first",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.store(
        "second",
        "Image (20×30)",
        &[("image", &png(20, 30))],
        "2026-11-01T11:00:00.000Z",
    );
    rig.open("");
    let two = SessionId(2);
    rig.host.open(two, &rig_request()).expect("opens");
    rig.select("first");
    // The clipboard's share runs one decode at a time, so this one waits.
    rig.host
        .update(
            two,
            &[UiEvent::Selected(Some(
                torchsnap_gadget_ui::Selection::new("history", "second"),
            ))],
            &HostView::default(),
        )
        .expect("updates");
    // The deadline comes after the first decode started; a deadline
    // before it would cancel that one too.
    started
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the first decode starts");

    fire.send(true).expect("the waiters listen");
    let notifies = [rig.next_notified(), rig.next_notified()];

    let (_, first) = detail(&valid(&rig.update(&notifies))).expect("a detail");
    assert_eq!(first[0], "text No preview");
    let second = rig
        .host
        .update(two, &notifies, &HostView::default())
        .expect("updates");
    let (_, second) = detail(&valid(&second)).expect("a detail");
    assert_eq!(second[0], "text No preview");
    assert_eq!(
        runs.load(Ordering::SeqCst),
        1,
        "the queued decode never ran"
    );
    drop(release);
}

#[test]
fn an_image_the_pool_refuses_has_no_preview_at_once() {
    let rig = rig();
    rig.store(
        "img",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    // One running job and a full queue in the clipboard's share.
    let (release, held) = mpsc::channel::<()>();
    let held = Arc::new(StdMutex::new(held));
    let jobs: Vec<_> = (0..=torchsnap_gadget_services::images::image_pool::MAX_WAITING_PER_SOURCE)
        .map(|_| {
            let held = Arc::clone(&held);
            rig.pool
                .spawn_for(DecodeSource::Gadget(ID.clone()), move || {
                    torchsnap_base::best_effort::discard(
                        held.lock().unwrap().recv(),
                        "the test ends the hold",
                    );
                })
                .expect("the share has room")
        })
        .collect();

    let (_, lines) = detail(&valid(&rig.select("img"))).expect("a detail");

    assert_eq!(lines[0], "text No preview");
    assert_eq!(rig.book.waiting_count(), 0);
    drop(release);
    drop(jobs);
}

#[test]
fn a_files_entry_shows_its_finder_icon_as_its_preview() {
    let rig = rig();
    rig.store(
        "file",
        "a.txt",
        &[("files", br#"["/tmp/x/a.txt"]"#), ("image", &png(32, 32))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    let (_, loading) = detail(&valid(&rig.select("file"))).expect("a detail");
    assert_eq!(loading[0], format!("icon {:?}", hero("document-duplicate")));

    let (_, lines) = detail(&valid(&rig.update(&[rig.next_notified()]))).expect("a detail");

    assert_eq!(
        lines[..3],
        [
            "image clip-file \"File icon\"".to_owned(),
            "text 1 file".to_owned(),
            "fact a.txt: /tmp/x".into(),
        ]
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("fact Size")),
        "{lines:?}"
    );
}

#[test]
fn removing_an_entry_forgets_its_preview() {
    let rig = rig();
    rig.store(
        "img",
        "Image (30×20)",
        &[("image", &png(30, 20))],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");
    rig.select("img");
    rig.update(&[rig.next_notified()]);
    assert!(rig.book.has_ready("img"));

    rig.update(&[action(&HistoryMsg::Delete("img".into()))]);

    assert!(!rig.book.has_ready("img"));
}

#[test]
fn a_ticket_nobody_waits_for_cannot_be_settled_or_taken() {
    let book = PreviewBook::default();

    assert!(!book.settle(41, None), "an unknown ticket hears nothing");
    assert!(book.take(41).is_none());
    assert_eq!(book.waiting_count(), 0);
}

#[test]
fn a_ticket_whose_decode_runs_is_kept_until_it_is_settled() {
    let book = PreviewBook::default();
    let ticket = book.wait();

    assert!(book.take(ticket).is_none(), "the decode has not ended");
    assert_eq!(book.waiting_count(), 1, "the ticket still waits");

    assert!(book.settle(ticket, None));
    assert!(matches!(book.take(ticket), Some(None)));
    assert_eq!(book.waiting_count(), 0, "a taken ticket is done with");
    assert!(book.take(ticket).is_none());
}

#[test]
fn the_book_keeps_the_last_four_previews() {
    let book = PreviewBook::default();
    let preview = |byte: u8| Preview {
        png: Arc::from(&[byte][..]),
        width: 1,
        height: 1,
    };
    for (n, id) in ["a", "b", "c", "d", "e"].into_iter().enumerate() {
        book.keep(id, preview(n as u8));
    }
    assert!(!book.has_ready("a"), "the oldest went");
    book.keep("b", preview(9));
    book.keep("f", preview(10));
    assert!(book.has_ready("b"), "keeping again makes it the newest");
    assert!(!book.has_ready("c"));
    assert_eq!(&book.ready("b").expect("kept").png[..], &[9]);

    book.forget_all();
    assert!(!book.has_ready("f"));
}

#[test]
fn a_files_entry_whose_list_is_no_json_shows_no_files() {
    let rig = rig();
    rig.store(
        "odd",
        "files",
        &[("files", b"not a json list")],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    let (_, lines) = detail(&valid(&rig.select("odd"))).expect("a detail");

    assert!(lines.contains(&"text 0 files".to_owned()), "{lines:?}");
}

#[test]
fn a_format_without_a_name_of_its_own_is_labelled_by_its_capitalised_id() {
    assert_eq!(format_label("text"), "Text");
    assert_eq!(format_label("rtf"), "Rich Text");
    assert_eq!(format_label("pdf"), "Pdf");
    assert_eq!(format_label("x"), "X");
    assert_eq!(format_label("ßtatus"), "SStatus");
    assert_eq!(format_label(""), "");
}

// ----- the titles ---------------------------------------------------------------

/// The titles the list shows, in order.
fn titles(view: &Tree) -> Vec<String> {
    rows(view).into_iter().map(|row| row.title).collect()
}

#[test]
fn a_text_of_whitespace_or_invisible_characters_gets_a_title_of_its_own() {
    let rig = rig();
    let texts = [
        "\n\n",
        "\r\n",
        " ",
        "   ",
        "\t",
        "\u{200B}\u{200D}",
        "\u{00A0} \n",
    ];
    for (n, text) in texts.into_iter().enumerate() {
        rig.store_text(
            &format!("e{n}"),
            text,
            &format!("2026-11-01T10:00:0{n}.000Z"),
        );
    }

    let view = valid(&rig.open(""));

    assert_eq!(
        titles(&view),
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
    let rig = rig();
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
    for (n, text) in texts.iter().enumerate() {
        rig.store_text(
            &format!("e{n}"),
            text,
            &format!("2026-11-01T10:00:0{n}.000Z"),
        );
    }

    let view = valid(&rig.open(""));

    assert_eq!(
        titles(&view),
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
fn paste_adds_the_platforms_ownership_marker_after_the_contents() {
    let rig = rig_on(Arc::new(read_preview), never(), Arc::new(MarkingClipboard));
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");

    let reply = rig.update(&[action(&HistoryMsg::Paste("e1".into()))]);

    assert_eq!(reply.effects, [Effect::Dismiss]);
    let pasted = std::mem::take(&mut *rig.pasted.lock().unwrap());
    assert_eq!(pasted.len(), 1);
    assert!(
        matches!(
            &pasted[0][..],
            [ClipboardContent::Text(text), ClipboardContent::Other(format, bytes)]
                if text == "apple" && format == "test.marker" && bytes.is_empty()
        ),
        "{} items",
        pasted[0].len()
    );
}

/// An entry whose formats the clipboard cannot take back leaves the
/// clipboard as it is, and so no marker is written either.
#[test]
fn paste_of_an_entry_without_contents_writes_nothing_and_dismisses() {
    let rig = rig_on(Arc::new(read_preview), never(), Arc::new(MarkingClipboard));
    rig.store(
        "broken",
        "Image (1x1)",
        &[("image", b"not a picture")],
        "2026-11-01T10:00:00.000Z",
    );
    rig.open("");

    let reply = rig.update(&[action(&HistoryMsg::Paste("broken".into()))]);

    assert_eq!(reply.effects, [Effect::Dismiss]);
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
fn an_event_the_history_does_not_handle_changes_nothing() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");

    let reply = rig.update(&[UiEvent::Setting {
        key: "retention_days".into(),
        value: "7".into(),
    }]);

    assert!(reply.tree.is_none());
    assert!(reply.effects.is_empty(), "{:?}", reply.effects);
}

#[test]
fn a_selection_that_cannot_be_loaded_says_so_and_shows_no_detail() {
    let rig = rig();
    rig.store_text("e1", "apple", "2026-11-01T10:00:00.000Z");
    rig.open("");
    rig.state
        .sql
        .execute("DROP TABLE clipboard_entries", &[])
        .expect("drop the table");

    let reply = rig.select("e1");

    let [Effect::ShowMessage(text)] = &reply.effects[..] else {
        panic!("one message, got {:?}", reply.effects);
    };
    assert!(text.starts_with("Loading the entry failed: "), "{text}");
    assert!(sends_no_detail(&reply));
}

#[test]
fn the_view_listens_to_the_selection() {
    let rig = rig();
    let opened = rig.open("");
    assert_eq!(
        opened.subscriptions,
        [torchsnap_gadget_services::host_api::views::ViewSubscription::Selection]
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
            surface: Default::default(),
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
    assert_eq!(rows(&view)[0].time, None);
    let (_, lines) = detail(&valid(&rig.select("e1"))).expect("a detail");
    assert!(
        !lines.iter().any(|line| line.starts_with("fact Copied")),
        "{lines:?}"
    );
}

// =========================================================
// The rows of an excerpt
// =========================================================

/// The rows of the history list as the view hands them over.
fn history_rows(
    tree: &mut Primitive<HistoryMsg>,
) -> Option<&mut ui::RowSource<Primitive<HistoryMsg>>> {
    match tree {
        Primitive::VirtualList(list) => Some(&mut list.rows),
        Primitive::Div(div) => div.children.iter_mut().find_map(history_rows),
        _ => None,
    }
}

#[test]
fn the_history_builds_rows_only_for_the_excerpt_the_host_is_sent() {
    use std::ops::Range;
    use torchsnap_gadget_ui::excerpt::{self, Asks, ExcerptAsk};

    let entries: Vec<ClipboardListEntry> = (0..100_000)
        .map(|index| ClipboardListEntry {
            id: format!("entry-{index}"),
            captured_at: "2026-11-28T10:00:00+01:00".into(),
            display_text: format!("copied text {index}"),
            primary_format: "text/plain".into(),
            blank: None,
        })
        .collect();
    let view = HistoryView {
        filter: None,
        entries: entries.into(),
        failed: None,
        detail: None,
    };
    let mut tree = view.view();

    let rows = history_rows(&mut tree).expect("the view holds the history list");
    assert!(rows.is_source(), "the view builds no row itself");
    assert_eq!(rows.len(), 100_000);
    // The list's source again, counting the ranges the cut asks it for.
    let asked: Arc<StdMutex<Vec<Range<usize>>>> = Arc::default();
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
    assert_eq!((list.total, list.offset, list.sent), (100_000, 900, 5));
    let sent: Vec<String> = history_rows(&mut tree)
        .expect("the cut keeps the list")
        .built()
        .iter()
        .filter_map(|row| ui::path::key_of(row).map(str::to_owned))
        .collect();
    let expected: Vec<String> = (900..905).map(|index| format!("entry-{index}")).collect();
    assert_eq!(sent, expected);
}
