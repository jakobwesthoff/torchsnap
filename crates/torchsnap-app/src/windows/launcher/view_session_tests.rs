// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher, on trees of primitives: which text
//! opens, feeds and closes a session, when the view shows as busy, what
//! the launcher shows when the host refuses a tree or the session ends,
//! where the selection goes and when the view hears of it, the way back,
//! running actions and the dwell, the view's effects, confirmations, the
//! excerpts of long lists, and the keys that follow the focus.
//!
//! The trees are built from the kit's components as a gadget builds them
//! and taken through `ViewTree::from_checked`, as the host takes a tree
//! its check passed. A node is named by its UI tree path: `/fruit/apple` is
//! the row keyed `apple` of the list keyed `fruit` at the root; the
//! renderer names it `view:<session>/fruit/apple`.

use crate::ports::launcher::ResultSource;
use crate::test_support::ids::gid;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use torchsnap_gadget_manifest::ItemId;
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_ui_kit::{Icon, Slot};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use torchsnap_base::error::SharedError;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::ParsedMarkdown;
use torchsnap_ui_kit::components::{List, ListEntry, Subtitle, list, list_entry};
use torchsnap_ui_kit::primitives::{DivProps, ImageSource, TextProps};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::{Actions, Primitive};

use super::super::Launcher;
use super::super::session::LauncherServices;
use super::*;
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    CollectionExcerpt, IconBytes, LauncherPort, OpenRefused, PostAction, SearchHandle,
    SearchMessage, SearchSink, SessionId, SourcedEntry, UpdateEntry, ViewSink,
};
use crate::test_support::mock_launcher::ViewCall;
use crate::windows::launcher::notice_bar;

// =========================================================
// A port with views
// =========================================================

/// Routes scripted prefixes to views, records every view call and every
/// search, and hands each session's sink to the test.
#[derive(Default)]
struct ViewPort {
    routes: Vec<(String, String, String)>,
    refuse_opens: bool,
    /// Prefixes that lead to a gadget's search.
    search_prefixes: Vec<String>,
    /// What every search answers.
    entries: Vec<SourcedEntry>,
    /// The prefix each view declares, by gadget and view.
    declared: Vec<(String, String, String)>,
    /// Views the gadget does not describe.
    missing: Vec<String>,
    /// Refuses an open while a session the launcher has not closed is
    /// live, as the host's lane does (`OpenRefused::AlreadyOpen`).
    one_live_session: bool,
    state: Mutex<PortState>,
}

#[derive(Default)]
struct PortState {
    calls: Vec<ViewCall>,
    searches: Vec<String>,
    sinks: HashMap<u64, ViewSink>,
    /// The sessions opened and not closed yet.
    live: Vec<u64>,
    /// Refuses every open from now on, as a gadget that stopped running.
    refusing: bool,
    /// The stamp of each `activate`, in order.
    activation_stamps: Vec<u64>,
    /// The version each session reported painted last. As the host does,
    /// the port drops an activation of an older version.
    painted: HashMap<u64, u64>,
    /// The stamp of each `send`, in order: its value, or `None`.
    stamps: Vec<Option<u64>>,
    routes_asked: usize,
    next_id: u64,
    next_seq: u64,
}

impl ViewPort {
    fn with_routes(routes: &[(&str, &str, &str)], refuse_opens: bool) -> Arc<Self> {
        Arc::new(Self {
            routes: routes
                .iter()
                .map(|(prefix, gadget, view)| {
                    (
                        (*prefix).to_owned(),
                        (*gadget).to_owned(),
                        (*view).to_owned(),
                    )
                })
                .collect(),
            refuse_opens,
            ..Self::default()
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, PortState> {
        self.state
            .lock()
            .expect("no test thread panics while holding the lock")
    }

    fn calls(&self) -> Vec<ViewCall> {
        std::mem::take(&mut self.state().calls)
    }

    fn searches(&self) -> Vec<String> {
        std::mem::take(&mut self.state().searches)
    }

    fn deliver(&self, id: u64, message: ViewMessage) {
        let state = self.state();
        let sink = state.sinks.get(&id).expect("the session was opened");
        sink(message);
    }
}

impl LauncherPort for ViewPort {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.state().searches.push(query);
        if !self.entries.is_empty() {
            sink(SearchMessage::Results {
                source: ResultSource::Gadget { id: gid("test") },
                entries: self.entries.clone(),
            });
        }
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(&self, _: &EntryRef, _: Slot, _: UserStamp) -> Result<PostAction, SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &GadgetId,
        _: &str,
        _: u64,
        _: Slot,
        _: UserStamp,
    ) -> Result<PostAction, SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn icon_bytes(&self, _: &Icon) -> Option<IconBytes> {
        None
    }

    fn route(&self, query: &str) -> Route {
        self.state().routes_asked += 1;
        if let Some(prefix) = self
            .search_prefixes
            .iter()
            .find(|prefix| query.starts_with(prefix.as_str()))
        {
            return Route::Search {
                gadget: gid("emoji"),
                prefix: prefix.clone(),
            };
        }
        self.routes
            .iter()
            .filter(|(prefix, _, _)| query.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _, _)| prefix.len())
            .map_or(Route::Plain, |(prefix, gadget, view)| Route::View {
                gadget: gid(gadget),
                view: view.clone(),
                prefix: prefix.clone(),
            })
    }

    fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        self.declared
            .iter()
            .find(|(owner, name, _)| gid(owner) == *gadget && name == view)
            .map(|(_, _, prefix)| prefix.clone())
    }

    fn open_view(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        if self.refuse_opens {
            return Err(OpenRefused::Closed);
        }
        if self.missing.contains(&request.view) {
            return Err(OpenRefused::NoSuchView(request.view.clone()));
        }
        let mut state = self.state();
        if state.refusing {
            return Err(OpenRefused::Closed);
        }
        if self.one_live_session && !state.live.is_empty() {
            return Err(OpenRefused::AlreadyOpen);
        }
        state.next_id += 1;
        let session = ViewSession {
            gadget: gadget.clone(),
            id: SessionId(state.next_id),
        };
        let id = state.next_id;
        state.live.push(id);
        state.calls.push(ViewCall::Open(gadget.clone(), request));
        state.sinks.insert(session.id.0, sink);
        Ok(session)
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        let mut state = self.state();
        state.calls.push(ViewCall::Send(session.clone(), input));
        state.stamps.push(stamp.map(|stamp| stamp.value));
        state.next_seq += 1;
        Some(state.next_seq)
    }

    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: UserActivation,
    ) -> bool {
        let mut state = self.state();
        if state
            .painted
            .get(&session.id.0)
            .is_some_and(|painted| version < *painted)
        {
            return false;
        }
        state.activation_stamps.push(activation.stamp().value);
        state.calls.push(ViewCall::Activate {
            session: session.clone(),
            version,
            path: path.to_owned(),
            slot,
        });
        true
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        let mut state = self.state();
        state.painted.insert(session.id.0, version);
        state
            .calls
            .push(ViewCall::Painted(session.clone(), version));
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        index: usize,
        _activation: UserActivation,
    ) -> bool {
        self.state().calls.push(ViewCall::OpenLink {
            session: session.clone(),
            version,
            path: path.to_owned(),
            index,
        });
        true
    }

    fn dismiss_view(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        _activation: UserActivation,
    ) -> bool {
        self.state().calls.push(ViewCall::Dismiss {
            session: session.clone(),
            version,
            path: path.to_owned(),
        });
        true
    }

    fn collection_excerpt(&self, session: &ViewSession, excerpt: CollectionExcerpt) {
        self.state()
            .calls
            .push(ViewCall::Excerpt(session.clone(), excerpt));
    }

    fn close(&self, session: &ViewSession) {
        let mut state = self.state();
        state.live.retain(|id| *id != session.id.0);
        state.calls.push(ViewCall::Close(session.clone()));
    }
}

// =========================================================
// Helpers
// =========================================================

fn launcher<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    launcher_over(port.clone(), cx)
}

/// The launcher over any port, not only a [`ViewPort`].
fn launcher_over(
    port: Arc<dyn LauncherPort>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::super::tests::test_settings(cx);
        let services = LauncherServices::without_gadgets(port, launcher_session, settings, cx)
            .on_test_executor();
        cx.set_global(services);
    });
    cx.add_window_view(Launcher::new)
}

fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

/// Draws the frames a new tree or a move asks for: the renderer lays the
/// tree out, a list or grid takes its size in the frame after its first,
/// and the report of a frame is complete once it was drawn.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

fn calc() -> Arc<ViewPort> {
    ViewPort::with_routes(
        &[("=", "calculator", "calc"), ("==", "calculator", "entry")],
        false,
    )
}

fn session(id: u64) -> ViewSession {
    ViewSession {
        gadget: gid("calculator"),
        id: SessionId(id),
    }
}

type Tree = Primitive<String>;

/// `tree` as the host passes a tree its check took, with every markdown
/// node parsed and every link of it kept.
fn checked(tree: Tree) -> Arc<ViewTree> {
    Arc::new(ViewTree::from_checked(tree, parsed, |_| HashMap::new()))
}

/// The host's parse of the markdown nodes `sources`, by path: each
/// document, and its links in reading order.
fn parsed(sources: &[(String, &str)]) -> ParsedMarkdown {
    fn links_in(blocks: &[torchsnap_markdown::Block], links: &mut Vec<String>) {
        for block in blocks {
            match block {
                torchsnap_markdown::Block::Heading { inlines, .. }
                | torchsnap_markdown::Block::Paragraph(inlines) => {
                    links.extend(inlines.iter().filter_map(|inline| inline.link.clone()));
                }
                torchsnap_markdown::Block::List { items, .. } => {
                    for item in items {
                        links_in(item, links);
                    }
                }
                torchsnap_markdown::Block::CodeBlock(_) => {}
            }
        }
    }
    let mut markdown = ParsedMarkdown::default();
    for (path, source) in sources {
        let document = torchsnap_markdown::parse(source);
        let mut links = Vec::new();
        links_in(&document.blocks, &mut links);
        let links = links
            .iter()
            .map(|url| torchsnap_gadget_ui::link::parse(url).expect("the test's links are valid"))
            .collect();
        markdown.documents.insert(path.clone(), Arc::new(document));
        markdown.links.insert(path.clone(), links);
    }
    markdown
}

/// A list entry keyed `key`, titled `title`, that runs `actions`.
fn row(key: &str, title: &str, actions: Actions<String>) -> Tree {
    list_entry(ListEntry {
        actions,
        ..ListEntry::new(key, Line::sanitized(title))
    })
}

/// A list keyed `key` of `rows`.
fn rows_list(key: &str, rows: Vec<Tree>) -> Tree {
    list(List::new(key, Line::sanitized(key), rows))
}

/// `children` one above the other in an unkeyed `div` that fills the
/// view's height.
fn column(children: Vec<Tree>) -> Tree {
    let mut column = DivProps {
        children,
        ..DivProps::default()
    };
    column.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    column.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    column.sizing.grow = 1.0;
    column.sizing.min.height = torchsnap_ui_kit::Size::Points(0.0);
    Tree::from(column)
}

/// A `div` keyed `key` around `child`.
fn keyed(key: &str, child: Tree) -> Tree {
    Tree::from(DivProps {
        key: Some(key.into()),
        children: vec![child],
        ..DivProps::default()
    })
}

fn text(content: &str) -> Tree {
    Tree::from(TextProps {
        text: Block::sanitized(content),
        ..TextProps::default()
    })
}

/// A list keyed `notes` of `notes`, each keyed and titled by its name.
fn tree(notes: &[&str]) -> Arc<ViewTree> {
    checked(rows_list(
        "notes",
        notes
            .iter()
            .map(|note| row(note, note, Actions::new()))
            .collect(),
    ))
}

fn update(
    session: u64,
    version: u64,
    tree: Option<Arc<ViewTree>>,
    refused: Option<&str>,
    failed: Option<&str>,
    covered: u64,
) -> ViewMessage {
    ViewMessage::Update {
        session: SessionId(session),
        version,
        tree,
        refused: refused.map(str::to_owned),
        failed: failed.map(str::to_owned),
        covered,
        effects: Vec::new(),
        stamp: None,
        gadget_initiated: false,
        entry: UpdateEntry::Update,
        subscribes_selection: false,
        images: Default::default(),
    }
}

fn opened_query(calls: &[ViewCall]) -> Vec<(String, String)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(_, request) => Some((request.view.clone(), request.query.clone())),
            _ => None,
        })
        .collect()
}

/// The keys of the rows of the list the shown tree is.
fn shown_keys(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    launcher.read_with(cx, |launcher, _| {
        let tree = launcher.view.as_ref()?.shown_tree()?;
        let Primitive::VirtualList(rows) = &*tree.tree else {
            panic!("the tree is a list");
        };
        Some(
            rows.rows
                .built()
                .iter()
                .filter_map(|row| path::key_of(row).map(str::to_owned))
                .collect(),
        )
    })
}

// =========================================================
// Opening, feeding and closing (A8, A9)
// =========================================================

#[gpui::test]
fn typing_the_prefix_opens_the_session_with_an_empty_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    port.searches();

    type_query(&launcher, "=", cx);

    let calls = port.calls();
    assert_eq!(opened_query(&calls), [("calc".to_owned(), String::new())]);
    let ViewCall::Open(_, request) = &calls[0] else {
        panic!("an open");
    };
    assert!(request.stamp.is_some(), "the keystroke's stamp");
    assert!(!request.rebuild);
    assert!(
        port.searches().is_empty(),
        "no search runs behind a view's prefix"
    );
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

#[gpui::test]
fn typing_on_sends_the_text_after_the_prefix(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.calls();

    type_query(&launcher, "=2+", cx);

    assert_eq!(
        port.calls(),
        [ViewCall::Send(session(1), ViewInput::Query("2+".into()))]
    );
}

#[gpui::test]
fn deleting_the_prefix_closes_the_session_and_the_plain_search_runs(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);
    port.calls();
    port.searches();

    type_query(&launcher, "2", cx);

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    assert_eq!(port.searches(), ["2"]);
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn a_longer_prefix_of_another_view_closes_the_first_and_opens_the_second(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.calls();

    type_query(&launcher, "==", cx);

    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(1)));
    assert_eq!(
        opened_query(&calls[1..]),
        [("entry".to_owned(), String::new())]
    );
}

#[gpui::test]
fn a_view_the_host_does_not_open_says_so_and_shows_no_view(cx: &mut TestAppContext) {
    let port = ViewPort::with_routes(&[("=", "calculator", "calc")], true);
    let (launcher, cx) = launcher(&port, cx);

    type_query(&launcher, "=", cx);

    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("calculator: the view could not open")
        );
    });
}

// =========================================================
// Busy (A13)
// =========================================================

#[test]
fn a_view_is_busy_150_ms_after_an_input_it_has_not_answered() {
    let start = Instant::now();
    let mut outstanding = Outstanding::opened(start);
    assert!(!outstanding.busy(start + Duration::from_millis(149)));
    assert!(outstanding.busy(start + Duration::from_millis(150)));

    outstanding.covered(0);
    assert!(
        !outstanding.busy(start + Duration::from_secs(1)),
        "the first update came"
    );

    outstanding.sent(1, start + Duration::from_secs(1), Some("2".into()));
    assert!(!outstanding.busy(start + Duration::from_millis(1149)));
    assert!(outstanding.busy(start + Duration::from_millis(1150)));
}

#[test]
fn an_update_of_a_call_that_started_before_a_later_input_leaves_the_view_busy() {
    let start = Instant::now();
    let mut outstanding = Outstanding::default();
    outstanding.sent(1, start, Some("2".into()));
    outstanding.sent(2, start + Duration::from_millis(100), Some("2+".into()));

    assert_eq!(outstanding.covered(1).as_deref(), Some("2"));
    let later = start + Duration::from_millis(260);
    assert!(outstanding.busy(later), "the second input is 160 ms old");
    assert!(
        !outstanding.busy(start + Duration::from_millis(240)),
        "counted from the oldest uncovered input"
    );
    assert_eq!(outstanding.covered(2).as_deref(), Some("2+"));
    assert!(!outstanding.busy(later));
}

#[gpui::test]
fn the_busy_indicator_shows_once_the_open_waited_150_ms(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);

    cx.executor().advance_clock(Duration::from_millis(149));
    cx.run_until_parked();
    assert!(!launcher.update(cx, |launcher, cx| launcher.view_busy(cx)));
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(launcher.update(cx, |launcher, cx| launcher.view_busy(cx)));

    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    cx.run_until_parked();
    assert!(!launcher.update(cx, |launcher, cx| launcher.view_busy(cx)));
}

/// Lets `time` pass and says whether the window draws the busy bar. The
/// window draws again only when something asked it to.
fn busy_bar_after(time: Duration, cx: &mut VisualTestContext) -> bool {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
    cx.debug_bounds("view-busy-bar").is_some()
}

#[gpui::test]
fn the_busy_bar_is_drawn_for_a_query_the_view_set_itself(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            None,
            vec![torchsnap_gadget_ui::Effect::SetQuery("2+".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(sends(&port.calls()), [ViewInput::Query("2+".into())]);

    assert!(!busy_bar_after(Duration::from_millis(149), cx));
    assert!(busy_bar_after(Duration::from_millis(1), cx));
}

#[gpui::test]
fn the_busy_bar_is_drawn_when_a_query_follows_an_unanswered_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(told_selections(&port).len(), 1, "the view heard of it");

    assert!(!busy_bar_after(Duration::from_millis(100), cx));
    type_query(&launcher, "=a", cx);
    assert!(!busy_bar_after(Duration::from_millis(49), cx));
    assert!(busy_bar_after(Duration::from_millis(1), cx));
}

#[gpui::test]
fn the_busy_bar_is_drawn_for_a_query_that_followed_an_answered_one(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    type_query(&launcher, "=1", cx);
    assert!(!busy_bar_after(Duration::from_millis(100), cx));
    type_query(&launcher, "=12", cx);
    port.deliver(1, update(1, 2, None, None, None, 1));

    assert!(!busy_bar_after(Duration::from_millis(149), cx));
    assert!(busy_bar_after(Duration::from_millis(1), cx));
}

// =========================================================
// Refused trees, failed calls, ended sessions (A14, A17)
// =========================================================

#[gpui::test]
fn a_refused_tree_keeps_the_last_good_tree_with_the_error_line(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    cx.run_until_parked();

    port.deliver(1, update(1, 1, None, Some("too deep"), None, 0));
    cx.run_until_parked();

    assert_eq!(shown_keys(&launcher, cx), Some(vec!["milk".to_owned()]));
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.view.as_ref().and_then(OpenedView::trouble_line),
            Some("calculator: too deep")
        );
    });
}

/// `message`, an update, with the session's `images` in place of its own.
fn with_images(message: ViewMessage, images: &[(&str, &[u8])]) -> ViewMessage {
    let ViewMessage::Update {
        session,
        version,
        tree,
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection,
        ..
    } = message
    else {
        unreachable!("built as an update");
    };
    ViewMessage::Update {
        session,
        version,
        tree,
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection,
        images: Arc::new(
            images
                .iter()
                .map(|(key, bytes)| {
                    (
                        ImageSource::Key((*key).to_owned()),
                        Arc::<[u8]>::from(*bytes),
                    )
                })
                .collect(),
        ),
    }
}

#[gpui::test]
fn every_update_brings_the_images_the_view_draws_now(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(1, 1, Some(tree(&["milk"])), None, None, 0),
            &[("photo", &[1])],
        ),
    );
    cx.run_until_parked();
    // Bytes can arrive with an update that brings no new tree.
    port.deliver(
        1,
        with_images(
            update(1, 1, None, None, None, 0),
            &[("photo", &[1]), ("later", &[2])],
        ),
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        let mut keys: Vec<String> = open
            .images
            .keys()
            .map(|source| format!("{source:?}"))
            .collect();
        keys.sort();
        assert_eq!(keys, [r#"Key("later")"#, r#"Key("photo")"#]);
    });
}

#[gpui::test]
fn a_picture_the_session_sent_is_decoded_and_drawn_in_the_view(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key("photo".into()),
        alt: Alt::Text(Line::sanitized("A cat")),
        fit: Default::default(),
    });
    // A box of its own, so the picture has a size to be decoded for.
    let frame = Tree::from(DivProps {
        key: Some("photo".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    });
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(8, 8))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(1, 1, Some(checked(column(vec![frame]))), None, None, 0),
            &[("photo", &png)],
        ),
    );
    // The first frame lays out the picture's box, the next asks for its
    // decode, and the decode's end draws it.
    settle(cx);

    let scale = cx.update(|window, _| window.scale_factor());
    let decoded = launcher.read_with(cx, |launcher, cx| {
        let open = launcher.view.as_ref().expect("the view is open");
        let requests = owner::image_requests(&open.keyboard.report, scale);
        let shown = launcher
            .content_images
            .read(cx)
            .shown(&open.session.gadget, &open.images);
        owner::FramePictures::new(requests, shown)
            .get("view:1/#0/photo/#0", &ImageSource::Key("photo".into()))
    });
    assert!(
        matches!(decoded, torchsnap_ui::primitive::Picture::Ready(_)),
        "the picture is decoded for the box it is drawn in: {decoded:?}"
    );
}

#[gpui::test]
fn a_refused_tree_for_a_new_query_shows_the_error_alone(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);

    port.deliver(1, update(1, 1, None, Some("too deep"), None, 1));
    cx.run_until_parked();

    assert_eq!(
        shown_keys(&launcher, cx),
        None,
        "the old tree answers another query"
    );
    launcher.read_with(cx, |launcher, _| {
        assert!(matches!(
            launcher.view.as_ref().and_then(|open| open.trouble.clone()),
            Some(ViewTrouble::RefusedForNewQuery(_))
        ));
    });

    port.deliver(1, update(1, 2, Some(tree(&["two"])), None, None, 1));
    cx.run_until_parked();
    assert_eq!(shown_keys(&launcher, cx), Some(vec!["two".to_owned()]));
}

#[gpui::test]
fn a_failed_call_keeps_the_view_and_names_the_gadget_in_the_footer(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    cx.run_until_parked();

    port.deliver(1, update(1, 1, None, None, Some("no history"), 0));
    cx.run_until_parked();

    assert_eq!(shown_keys(&launcher, cx), Some(vec!["milk".to_owned()]));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: no history".to_owned())
    );
}

#[gpui::test]
fn an_open_that_fails_shows_no_view_and_the_gadgets_reason(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);

    port.deliver(
        1,
        ViewMessage::Failed {
            session: SessionId(1),
            reason: "no history".into(),
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, cx| {
        assert!(launcher.view.is_none());
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("calculator: no history")
        );
        assert_eq!(
            launcher.input.read(cx).text().to_string(),
            "=2",
            "the text stays"
        );
    });
}

#[test]
fn an_ended_session_says_what_happened_unless_the_user_did_it_or_a_notice_says_it() {
    assert_eq!(end_line(EndReason::Crashed, "Calculator"), None);
    assert_eq!(end_line(EndReason::Disabled, "Calculator"), None);
    assert_eq!(
        end_line(EndReason::Failed, "Calculator").as_deref(),
        Some("Calculator: could not continue")
    );
}

#[gpui::test]
fn an_ended_prefix_view_leaves_the_text_and_shows_the_plain_list_for_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);
    port.searches();
    port.calls();

    port.deliver(
        1,
        ViewMessage::Ended {
            session: SessionId(1),
            reason: EndReason::Failed,
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, cx| {
        assert!(launcher.view.is_none());
        assert_eq!(launcher.input.read(cx).text().to_string(), "=2");
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("calculator: could not continue")
        );
    });
    assert_eq!(port.searches(), ["=2"], "searched without routing again");
    assert!(port.calls().is_empty(), "no new open");
}

#[gpui::test]
fn a_message_of_a_closed_session_is_dropped(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    type_query(&launcher, "==", cx);

    port.deliver(
        1,
        ViewMessage::Failed {
            session: SessionId(1),
            reason: "late".into(),
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.view.as_ref().map(|open| open.view.as_str()),
            Some("entry")
        );
        assert_eq!(launcher.footer_text(), None);
    });
}

// =========================================================
// The selection, the footer and the selection's rest (A10, A11, A15, A16)
// =========================================================

/// A list keyed `fruit`: a row keyed `result`, titled `result`, that
/// copies, above a row for each of `fruit` that pastes it; `cherry` can be
/// deleted too.
fn fruit_view(result: &str, fruit: &[&str]) -> Arc<ViewTree> {
    let mut rows = vec![row(
        "result",
        result,
        Actions::new().primary("Copy", "copy".to_owned()),
    )];
    rows.extend(fruit.iter().map(|name| {
        let actions = Actions::new().primary("Paste", format!("paste {name}"));
        let actions = if *name == "cherry" {
            actions.delete(format!("delete {name}"))
        } else {
            actions
        };
        row(name, name, actions)
    }));
    checked(rows_list("fruit", rows))
}

/// The UI tree path of the row keyed `key` of the fruit list.
fn fruit_row(key: &str) -> String {
    format!("/fruit/{key}")
}

/// The fruit view under the result `4`, and whether the view asks for
/// the selection.
fn calc_tree(fruit: &[&str], subscribes: bool) -> (Arc<ViewTree>, bool) {
    (fruit_view("4", fruit), subscribes)
}

fn tree_update(
    session: u64,
    version: u64,
    tree: (Arc<ViewTree>, bool),
    covered: u64,
) -> ViewMessage {
    let (tree, subscribes) = tree;
    let ViewMessage::Update {
        session,
        version,
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        images,
        ..
    } = update(session, version, None, None, None, covered)
    else {
        unreachable!("built as an update");
    };
    ViewMessage::Update {
        session,
        version,
        tree: Some(tree),
        refused,
        failed,
        covered,
        effects,
        stamp,
        gadget_initiated,
        entry,
        subscribes_selection: subscribes,
        images,
    }
}

/// The key of the selection that counts while the field has focus: the
/// active stop's.
fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref()?.keyboard.current(None)?.key
    })
}

/// A launcher on `=` with the fruit tree as its first tree.
fn on_fruit<'a>(
    port: &Arc<ViewPort>,
    subscribes: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(
            1,
            1,
            calc_tree(&["apple", "banana", "cherry"], subscribes),
            0,
        ),
    );
    settle(cx);
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn the_selection_starts_on_the_first_row_moves_through_the_rows_and_resets_per_query(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));

    cx.simulate_keystrokes("down");
    type_query(&launcher, "=a", cx);
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("result"),
        "a new query"
    );
}

#[gpui::test]
fn the_selection_follows_its_key_across_trees_and_a_gone_key_clamps_by_place(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));

    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["avocado", "apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("banana"),
        "same key"
    );

    port.deliver(1, tree_update(1, 3, calc_tree(&["kiwi", "lime"], false), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("lime"),
        "the third row is gone: the last one"
    );
}

#[gpui::test]
fn the_footer_shows_the_slots_of_the_selected_actionable(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    let primary = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.footer_state(None, gpui::OperatingSystem::Mac).primary)
                .map(|hint| hint.label)
        })
    };
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Copy"));
    cx.simulate_keystrokes("down");
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Paste"));
}

/// The selections sent since the last look, each with its stamp.
fn selections(port: &ViewPort) -> Vec<(Option<String>, Option<u64>)> {
    let mut state = port.state();
    let calls = std::mem::take(&mut state.calls);
    let stamps = std::mem::take(&mut state.stamps);
    calls
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Send(_, input) => Some(input),
            _ => None,
        })
        .zip(stamps)
        .filter_map(|(input, stamp)| match input {
            ViewInput::Selected(selection) => Some((selection.map(|told| told.key), stamp)),
            ViewInput::Query(_) => None,
        })
        .collect()
}

/// The selections sent since the last look, by their stop's key path and
/// their key.
fn told_selections(port: &ViewPort) -> Vec<Option<(String, String)>> {
    let mut state = port.state();
    state.stamps.clear();
    std::mem::take(&mut state.calls)
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Send(_, ViewInput::Selected(selection)) => {
                Some(selection.map(|told| (told.stop_key_path, told.key)))
            }
            _ => None,
        })
        .collect()
}

/// Keys are unique only among siblings, so the view hears the key path of
/// the stop the selection rests in beside the key.
#[gpui::test]
fn the_selection_a_view_hears_names_its_stop_s_key_path(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        told_selections(&port),
        [Some(("fruit".to_owned(), "result".to_owned()))]
    );
}

/// A `select` that names a stop's key path selects in that stop, past an
/// earlier one that holds the same key.
#[gpui::test]
fn a_select_that_names_a_stop_selects_there(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let pear = || {
        row(
            "pear",
            "pear",
            Actions::new().primary("Paste", "paste".to_owned()),
        )
    };
    let first = || {
        row(
            "first",
            "first",
            Actions::new().primary("Paste", "first".to_owned()),
        )
    };
    let two = checked(column(vec![
        rows_list("left", vec![first(), pear()]),
        rows_list("right", vec![first(), pear()]),
    ]));
    port.deliver(
        1,
        view_update(1, 2, Some(two), Vec::new(), Origin::Launcher),
    );
    cx.run_until_parked();
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            3,
            None,
            vec![Effect::Select(torchsnap_gadget_ui::SelectTarget::in_stop(
                "right", "pear",
            ))],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    let in_list = |key_path: &str, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher.view.as_ref()?.keyboard.selected_key_in(key_path)
        })
    };
    assert_eq!(in_list("right", cx).as_deref(), Some("pear"));
    assert_eq!(
        in_list("left", cx).as_deref(),
        Some("first"),
        "left keeps its row"
    );
}

#[gpui::test]
fn the_selection_reaches_a_subscribed_view_after_it_rested_50_ms(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], true), 0),
    );
    cx.run_until_parked();
    port.state().stamps.clear();
    port.state()
        .calls
        .retain(|call| matches!(call, ViewCall::Send(..)));
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the first subscribed tree hears where the selection is"
    );

    cx.simulate_keystrokes("down");
    cx.executor()
        .advance_clock(SELECTION_DELAY - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(selections(&port).is_empty(), "not before the rest");
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "a newer move restarts the rest: {sent:?}");
    assert_eq!(sent[0].0.as_deref(), Some("banana"));
    assert!(sent[0].1.is_some(), "the move's stamp");

    // A tree that keeps the key says nothing; one that drops it clamps
    // and tells the view.
    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["apple", "banana"], true), 0),
    );
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
    port.deliver(1, tree_update(1, 3, calc_tree(&["apple"], true), 0));
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selections(&port), [(Some("apple".to_owned()), None)]);
}

#[gpui::test]
fn a_view_that_does_not_subscribe_hears_no_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
}

#[gpui::test]
fn typing_a_new_query_tells_a_subscribed_view_the_first_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);
    cx.simulate_keystrokes("down down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selections(&port)[0].0.as_deref(), Some("banana"));

    type_query(&launcher, "=ch", cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the new query put the selection back on the first row"
    );
}

// =========================================================
// Escape and the view stack (A18 to A24)
// =========================================================

use super::super::escape::{Activation, EscapeOutcome};
use super::super::view_stack::{MAX_STACK, OpenOrigin, RequestedView, StackLevel};
use torchsnap_base::settings::keys::{EscapeMode, LauncherEscape};

fn field(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.input.read(cx).text().to_string()
    })
}

fn outcome(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> EscapeOutcome {
    launcher.read_with(cx, |launcher, cx| launcher.escape_outcome(false, None, cx))
}

fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
}

fn set_escape_mode(launcher: &Entity<Launcher>, mode: EscapeMode, cx: &mut VisualTestContext) {
    launcher.update(cx, |_, cx| {
        let settings = session::services(cx).settings.clone();
        settings.update(cx, |settings, cx| settings.set::<LauncherEscape>(mode, cx));
    });
}

fn rows(titles: &[&str]) -> Vec<SourcedEntry> {
    titles
        .iter()
        .enumerate()
        .map(|(index, title)| SourcedEntry {
            source: gid("test"),
            id: (*title).into(),
            title: (*title).into(),
            subtitle: None,
            icon: None,
            score: 1000 - index as u32,
            title_positions: Vec::new(),
            subtitle_positions: Vec::new(),
            actions: vec![Action::unlabeled(Slot::Primary)],
        })
        .collect()
}

/// A port with the calculator's views, the `:` search prefix, three rows
/// for every search, and `=` declared for the `calc` view.
fn stack_port() -> Arc<ViewPort> {
    Arc::new(ViewPort {
        routes: vec![("=".into(), "calculator".into(), "calc".into())],
        search_prefixes: vec![":".into()],
        entries: rows(&["alpha", "beta", "gamma"]),
        declared: vec![("calculator".into(), "calc".into(), "=".into())],
        ..ViewPort::default()
    })
}

fn request(view: &str, query: &str) -> RequestedView {
    RequestedView {
        gadget: gid("calculator"),
        view: view.into(),
        argument: None,
        query: query.into(),
    }
}

fn open_from(
    launcher: &Entity<Launcher>,
    view: RequestedView,
    origin: OpenOrigin,
    cx: &mut VisualTestContext,
) {
    launcher.update_in(cx, |launcher, window, cx| {
        let stamp = session::interaction(cx).bump();
        launcher.open_requested_view(view, origin, stamp, window, cx);
    });
    cx.run_until_parked();
}

fn opened(calls: &[ViewCall]) -> Vec<OpenView> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(_, request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

/// The row keyed `key` of the fruit list, as a view stack remembers it.
fn remembered_fruit(key: &str) -> RememberedItem {
    RememberedItem {
        key_path: "fruit".into(),
        key: key.into(),
    }
}

#[gpui::test]
fn escape_on_a_search_prefix_list_clears_the_whole_query_then_dismisses(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, ":smile", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn escape_by_prefix_on_a_search_prefix_list_clears_the_query_then_the_prefix_then_dismisses(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn a_refused_shortcut_view_after_a_search_prefix_leaves_escape_to_dismiss(cx: &mut TestAppContext) {
    let port = Arc::new(ViewPort {
        missing: vec!["entry".into()],
        ..Arc::into_inner(stack_port()).expect("the only handle")
    });
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, ":", cx);

    open_from(&launcher, request("entry", ""), OpenOrigin::Shortcut, cx);

    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn going_back_to_a_search_prefix_list_keeps_the_prefix_for_escape(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), ":smile");
    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
}

#[gpui::test]
fn a_view_that_ends_over_a_search_prefix_list_keeps_the_prefix_for_escape(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, ":smile", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);

    port.deliver(
        1,
        ViewMessage::Ended {
            session: SessionId(1),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), ":smile");
    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
}

#[gpui::test]
fn a_view_that_ends_over_a_prefix_view_shows_the_list_for_that_views_text(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);
    open_from(&launcher, request("entry", "h1"), OpenOrigin::View, cx);
    port.searches();

    port.deliver(
        2,
        ViewMessage::Ended {
            session: SessionId(2),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=2");
    assert_eq!(port.searches(), ["=2"]);
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn escape_on_a_prefix_view_clears_the_whole_field_and_closes_the_view(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn escape_on_a_bare_prefix_clears_it_and_closes_the_view(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::ClearQuery);

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn escape_set_to_close_closes_from_a_search_prefix_a_prefix_view_and_a_stacked_view(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Close, cx);

    type_query(&launcher, ":smile", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "=2", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn the_escape_hint_follows_the_mode(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let hint = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| launcher.escape_hint(false, None, cx))
    };
    assert_eq!(hint(&launcher, cx), "Clear");
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    assert_eq!(hint(&launcher, cx), "Remove prefix");
    set_escape_mode(&launcher, EscapeMode::Close, cx);
    assert_eq!(hint(&launcher, cx), "Close");
}

#[gpui::test]
fn escape_by_prefix_on_a_prefix_view_clears_the_text_after_the_prefix_then_the_prefix(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    type_query(&launcher, "=2", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), "=");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn an_action_opened_view_goes_back_to_the_query_the_rows_and_the_row_it_came_from(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down down");
    port.calls();

    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    let calls = port.calls();
    assert_eq!(opened(&calls).len(), 1);
    assert_eq!(field(&launcher, cx), "", "the field holds the view's query");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Back);
    port.searches();

    escape(cx);

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    assert_eq!(field(&launcher, cx), "a");
    assert_eq!(port.searches(), ["a"]);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher.selected_entry().map(|entry| entry.id.clone())
    });
    assert_eq!(selected, Some(ItemId::new("gamma")), "the third row again");
}

#[gpui::test]
fn typing_in_a_view_an_action_opened_goes_to_the_view_without_routing(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    port.calls();
    let routes = port.state().routes_asked;

    type_query(&launcher, "=x", cx);

    assert_eq!(
        port.calls(),
        [ViewCall::Send(session(1), ViewInput::Query("=x".into()))]
    );
    assert_eq!(
        port.state().routes_asked,
        routes,
        "no route for a view's own text"
    );
}

#[gpui::test]
fn back_from_a_view_opened_view_rebuilds_the_previous_view_once_without_routing(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    port.calls();
    let routes = port.state().routes_asked;
    let counter = launcher.update(cx, |_, cx| session::interaction(cx).current());

    escape(cx);

    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    let reopened = opened(&calls);
    assert_eq!(reopened.len(), 1, "exactly one open");
    assert_eq!(reopened[0].view, "calc");
    assert!(reopened[0].rebuild);
    assert_eq!(reopened[0].stamp, None);
    assert_eq!(
        reopened[0].remembered,
        Some(remembered_fruit("banana")),
        "a long list opens around the remembered item"
    );
    assert_eq!(port.state().routes_asked, routes, "no route");
    assert_eq!(
        launcher.update(cx, |_, cx| session::interaction(cx).current()),
        counter,
        "the counter stays"
    );
    assert_eq!(field(&launcher, cx), "=");

    // The first tree of the rebuilt view selects the remembered item.
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(
        outcome(&launcher, cx),
        EscapeOutcome::ClearQuery,
        "the typed prefix view at the bottom keeps its Escape"
    );
}

#[gpui::test]
fn a_remembered_item_the_rebuilt_view_no_longer_has_leaves_the_first_row_selected(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);

    port.deliver(3, tree_update(3, 1, calc_tree(&["apple"], false), 0));
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

/// The `=` view rebuilt after an Escape from a view it opened, with
/// banana remembered and no tree yet.
fn rebuilding_with_banana_remembered(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        tree_update(1, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);
    assert!(launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.remembered == Some(remembered_fruit("banana")))
    }));
    (port, launcher, cx)
}

#[gpui::test]
fn the_first_tree_of_a_rebuild_without_the_remembered_item_takes_enter_at_once(
    cx: &mut TestAppContext,
) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);
    let mut rebuilt = tree_update(3, 1, calc_tree(&["apple"], false), 0);
    if let ViewMessage::Update { entry, .. } = &mut rebuilt {
        *entry = UpdateEntry::Rebuild;
    }
    port.deliver(3, rebuilt);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn typing_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    // The answer to the typing still holds banana.
    type_query(&launcher, "=an", cx);
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_query_the_gadget_sets_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        3,
        view_update(
            3,
            1,
            None,
            vec![Effect::SetQuery("an".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    // The answer to the new query still holds banana.
    port.deliver(
        3,
        tree_update(3, 2, calc_tree(&["apple", "banana"], false), 1),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_move_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    press(cx, "down");
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn the_pointer_during_a_rebuild_overrides_the_remembered_item(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(3),
            "view:3/fruit/apple",
            gpui::Point::default(),
            None,
            cx,
        );
    });
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_rebuild_that_fails_goes_one_more_level_back_with_the_gadgets_reason(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    escape(cx);
    port.searches();

    port.deliver(
        3,
        ViewMessage::Failed {
            session: SessionId(3),
            reason: "no entry".into(),
        },
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert_eq!(port.searches(), ["a"]);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: no entry".to_owned())
    );
}

#[gpui::test]
fn a_rebuild_the_host_refuses_goes_one_more_level_back(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.state().refusing = true;
    port.searches();

    escape(cx);

    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert_eq!(port.searches(), ["a"]);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: the view could not open".to_owned())
    );
}

#[gpui::test]
fn a_full_stack_replaces_its_top_and_a_dismiss_clears_it(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("v0", ""), OpenOrigin::Results, cx);
    for level in 1..=6 {
        open_from(
            &launcher,
            request(&format!("v{level}"), ""),
            OpenOrigin::View,
            cx,
        );
    }
    let stack = launcher.read_with(cx, |launcher, _| launcher.stack.clone());
    assert_eq!(stack.len(), MAX_STACK);
    assert!(
        matches!(&stack[0], StackLevel::Results { .. }),
        "the bottom stays"
    );

    launcher.update_in(cx, |launcher, window, cx| launcher.reset(window, cx));
    cx.run_until_parked();
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.stack.is_empty());
        assert!(launcher.view.is_none());
    });
}

#[gpui::test]
fn a_view_with_a_prefix_opens_by_action_as_if_typed_and_clears_the_stack(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);

    open_from(&launcher, request("calc", "2"), OpenOrigin::Results, cx);

    assert_eq!(field(&launcher, cx), "=2");
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.stack.is_empty());
        assert!(matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Prefix { .. })
        ));
    });
    // As if typed: Escape clears the field and closes the view, with no
    // way back to the result list.
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn an_open_with_an_argument_reaches_the_host(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    open_from(
        &launcher,
        RequestedView {
            argument: Some("h7".into()),
            ..request("entry", "")
        },
        OpenOrigin::Results,
        cx,
    );
    let calls = port.calls();
    assert_eq!(opened(&calls)[0].argument.as_deref(), Some("h7"));
}

#[gpui::test]
fn escape_at_a_shortcut_opened_view_dismisses(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Shortcut, cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
    type_query(&launcher, "x", cx);
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::ClearQuery);
}

#[gpui::test]
fn an_ended_action_opened_view_returns_to_its_result_list(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.searches();

    port.deliver(
        2,
        ViewMessage::Ended {
            session: SessionId(2),
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert!(launcher.stack.is_empty());
        // The crash's record arrives after the end of its view, and the
        // notice made from it names the gadget.
        assert_eq!(launcher.footer_text(), None);
    });
    assert_eq!(field(&launcher, cx), "a");
    assert_eq!(port.searches(), ["a"]);
}

// =========================================================
// Running a view's actions and the dwell (A28, A41)
// =========================================================

use super::super::{CHANGE_DELAY, CHANGED_NOTICE};

/// Who caused the call an update answers, as the host's lane tells it.
#[derive(Debug, Clone, Copy)]
enum Origin {
    /// Events of the user's only: typing, a move, an action.
    User(UserStamp),
    /// Only the launcher's own report of where the selection rests.
    Launcher,
    /// The gadget on its own: a timer, a `notify`, a setting change, the
    /// echo of its `set-query`.
    Gadget,
    /// The gadget's own events beside the user's in one call.
    Mixed(UserStamp),
}

/// An update of session `session` with what a test needs of it.
fn view_update(
    session: u64,
    version: u64,
    tree: Option<Arc<ViewTree>>,
    effects: Vec<torchsnap_gadget_ui::Effect>,
    origin: Origin,
) -> ViewMessage {
    let (stamp, gadget_initiated) = match origin {
        Origin::User(stamp) => (Some(stamp), false),
        Origin::Launcher => (None, false),
        Origin::Gadget => (None, true),
        Origin::Mixed(stamp) => (Some(stamp), true),
    };
    ViewMessage::Update {
        session: SessionId(session),
        version,
        tree,
        refused: None,
        failed: None,
        covered: 0,
        effects,
        stamp,
        gadget_initiated,
        entry: UpdateEntry::Update,
        subscribes_selection: false,
        images: Default::default(),
    }
}

/// The stamp of the launcher's latest interaction, or of the one `back`
/// interactions before it.
fn stamp_of(launcher: &Entity<Launcher>, back: u64, cx: &mut VisualTestContext) -> UserStamp {
    let latest = launcher.update(cx, |_, cx| session::interaction(cx).current());
    UserStamp {
        value: latest - back,
        user_event_at: Instant::now(),
    }
}

fn latest(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u64 {
    launcher.update(cx, |_, cx| session::interaction(cx).current())
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn activations(calls: &[ViewCall]) -> Vec<(u64, String, Slot)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Activate {
                version,
                path,
                slot,
                ..
            } => Some((*version, path.clone(), *slot)),
            _ => None,
        })
        .collect()
}

/// A click on the actionable the renderer names `path`, in the frame of
/// tree `version` of session `session`, as the renderer reports one.
fn click(
    launcher: &Entity<Launcher>,
    (session, version): (u64, u64),
    path: &str,
    cx: &mut VisualTestContext,
) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.click_view_actionable(
            SessionId(session),
            version,
            path,
            Slot::Primary,
            window,
            cx,
        );
    });
    cx.run_until_parked();
}

/// A launcher on `=` whose first tree, answering the open, is the fruit
/// view, painted and past any dwell.
fn on_fruit_view<'a>(
    port: &Arc<ViewPort>,
    fruit: &[&str],
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("4", fruit)),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn the_launcher_reports_each_tree_it_paints_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("4", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    port.deliver(1, view_update(1, 1, None, Vec::new(), Origin::Launcher));
    cx.run_until_parked();
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    settle(cx);

    let painted: Vec<u64> = port
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Painted(_, version) => Some(version),
            _ => None,
        })
        .collect();
    assert_eq!(painted, [1, 2]);
}

#[gpui::test]
fn enter_runs_the_selected_actionables_primary_of_the_painted_tree(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);

    press(cx, "enter");
    press(cx, "down enter");

    assert_eq!(
        activations(&port.calls()),
        [
            (1, fruit_row("result"), Slot::Primary),
            (1, fruit_row("apple"), Slot::Primary),
        ]
    );
}

#[gpui::test]
fn a_slot_key_runs_the_actionables_slot_and_falls_through_when_it_lacks_it(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);

    press(cx, "down down cmd-backspace");
    assert_eq!(
        activations(&port.calls()),
        [(1, fruit_row("cherry"), Slot::Delete)]
    );
    assert_eq!(field(&launcher, cx), "=", "the key did not reach the field");

    type_query(&launcher, "=2", cx);
    port.calls();
    // The result row fills no delete slot: the key deletes the field's
    // text.
    press(cx, "cmd-backspace");
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(field(&launcher, cx), "");
}

/// A list keyed `fruit` the gadget filters itself, each row pasting its
/// fruit.
fn picked_list(fruit: &[&str]) -> Arc<ViewTree> {
    checked(rows_list(
        "fruit",
        fruit
            .iter()
            .map(|name| {
                row(
                    name,
                    name,
                    Actions::new().primary("Paste", format!("paste {name}")),
                )
            })
            .collect(),
    ))
}

/// The `=` view showing `first` with the selection moved to `moved_to`,
/// then the user typing `2`, answered by `answer`.
fn typed_over<'a>(
    first: Arc<ViewTree>,
    moved_to: &str,
    answer: Arc<ViewTree>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(first), None, None, 0));
    cx.run_until_parked();
    while selected(&launcher, cx).is_some_and(|key| key != moved_to) {
        press(cx, "down");
    }
    type_query(&launcher, "=2", cx);
    let covered = port.state().next_seq;
    port.deliver(1, update(1, 2, Some(answer), None, None, covered));
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn the_tree_answering_a_new_query_selects_its_first_row_over_the_old_key(cx: &mut TestAppContext) {
    let (launcher, cx) = typed_over(
        picked_list(&["apple", "banana", "cherry"]),
        "cherry",
        picked_list(&["banana", "cherry"]),
        cx,
    );

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn the_tree_answering_a_new_query_after_an_empty_one_selects_its_first_row(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = typed_over(
        picked_list(&[]),
        "",
        picked_list(&["apple", "banana", "cherry"]),
        cx,
    );

    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
}

#[gpui::test]
fn a_move_before_the_answer_keeps_the_users_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    press(cx, "down");
    let covered = port.state().next_seq;

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["avocado", "banana", "cherry"])),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn the_pointer_before_the_answer_keeps_the_pointed_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(1),
            "view:1/fruit/banana",
            gpui::Point::default(),
            None,
            cx,
        );
    });
    let covered = port.state().next_seq;

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["avocado", "banana", "cherry"])),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_tree_that_answers_an_older_query_leaves_the_reset_to_the_newest(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"])),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    let older = port.state().next_seq;
    type_query(&launcher, "=23", cx);
    let newest = port.state().next_seq;

    // A reset would select kiwi; the tree keeps the key instead.
    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["kiwi", "apple", "banana"])),
            None,
            None,
            older,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));

    port.deliver(
        1,
        update(
            1,
            3,
            Some(picked_list(&["lime", "apple"])),
            None,
            None,
            newest,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("lime"));
}

#[gpui::test]
fn a_click_on_an_actionable_selects_it_and_runs_its_primary(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let before = latest(&launcher, cx);

    click(&launcher, (1, 1), "view:1/fruit/cherry", cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(
        activations(&port.calls()),
        [(1, fruit_row("cherry"), Slot::Primary)]
    );
    assert!(
        latest(&launcher, cx) > before,
        "the click is an interaction"
    );
}

#[gpui::test]
fn a_click_on_an_unselected_actionable_runs_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    port.state().activation_stamps.clear();

    click(&launcher, (1, 1), "view:1/fruit/cherry", cx);

    let latest = latest(&launcher, cx);
    assert_eq!(port.state().activation_stamps, [latest]);
}

#[gpui::test]
fn a_resting_selection_reaches_the_view_before_the_action(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DELAY);
    port.calls();

    press(cx, "down enter");

    let calls = port.calls();
    let selected_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Send(_, ViewInput::Selected(Some(told))) if told.key == "apple"))
        .expect("the selection went out");
    let activated_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Activate { .. }))
        .expect("the action ran");
    assert!(selected_at < activated_at, "{calls:?}");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert!(
        !port
            .calls()
            .iter()
            .any(|call| matches!(call, ViewCall::Send(..))),
        "the rest sends nothing more"
    );
}

#[gpui::test]
fn a_changed_actionable_holds_enter_for_the_dwell_then_runs(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(1));
    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

/// The update of a call whose only event was the completion of a task's
/// request: it carries the stamp the request inherited, is the user's change
/// while it carries one and the gadget's own without, and reports no launcher
/// event as covered.
fn completion_update(
    session: u64,
    version: u64,
    tree: Arc<ViewTree>,
    effects: Vec<torchsnap_gadget_ui::Effect>,
    stamp: Option<UserStamp>,
) -> ViewMessage {
    let origin = stamp.map_or(Origin::Gadget, Origin::User);
    view_update(session, version, Some(tree), effects, origin)
}

#[gpui::test]
fn a_stamped_completion_that_changes_the_selected_row_is_the_users_change_and_holds_no_enter(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let inherited = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        completion_update(
            1,
            2,
            fruit_view("5", &["apple"]),
            Vec::new(),
            Some(inherited),
        ),
    );
    cx.run_until_parked();
    port.calls();

    // The completion carries the stamp of the user's input, so its tree
    // is the user's change and Enter is not held.
    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1, "no dwell holds Enter");
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        None
    );
}

#[gpui::test]
fn an_unstamped_completion_update_answers_no_input_so_its_select_is_dropped_and_its_tree_takes_the_dwell(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let before = selected(&launcher, cx);

    // A sleep's completion carries no stamp, so its select is the host's
    // doing and its tree is not an answer to the user.
    port.deliver(
        1,
        completion_update(
            1,
            2,
            fruit_view("5", &["apple", "cherry"]),
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            None,
        ),
    );
    cx.run_until_parked();
    port.calls();

    assert_eq!(selected(&launcher, cx), before, "the select was dropped");
    press(cx, "enter");
    assert!(
        activations(&port.calls()).is_empty(),
        "the changed row holds Enter for the dwell"
    );
}

#[gpui::test]
fn a_changed_actionable_holds_enter_through_a_later_tree_that_leaves_it_as_it_is(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(100));
    // The row the selection rests on reads as in the tree before.
    port.deliver(
        1,
        view_update(
            1,
            3,
            Some(fruit_view("5", &["apple", "banana"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(101));
    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty(), "held");
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn another_item_under_an_unmoved_selection_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "banana", "cherry"], cx);
    press(cx, "down down");
    cx.executor().advance_clock(CHANGE_DELAY);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("4", &["apple", "cherry"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty(), "held");

    // A move of the user's own lifts it.
    press(cx, "up enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_select_answering_the_users_move_runs_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_tree_answering_the_users_move_that_changes_the_actionable_runs_at_once(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_tree_of_a_tick_beside_the_users_move_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple"])),
            Vec::new(),
            Origin::Mixed(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_of_a_call_with_the_gadgets_own_events_holds_enter(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::Mixed(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_in_the_tree_that_answered_the_typing_runs_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    type_query(&launcher, "=c", cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("5", &["apple", "cherry"])),
            vec![torchsnap_gadget_ui::Effect::Select("cherry".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(2, fruit_row("cherry"), Slot::Primary)]
    );
}

#[gpui::test]
fn the_tree_answering_a_set_query_echo_takes_the_dwell(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![torchsnap_gadget_ui::Effect::SetQuery("1".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(fruit_view("1", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn enter_right_after_the_first_tree_of_a_typed_view_runs(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=1+1", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("2", &["apple"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(50));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn enter_after_a_rebuild_lost_the_remembered_item_is_held(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(fruit_view("4", &["apple", "banana"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    press(cx, "down down");
    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);
    escape(cx);
    port.deliver(
        3,
        view_update(
            3,
            1,
            Some(fruit_view("4", &["apple"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    port.calls();

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
}

// =========================================================
// A view's effects in the launcher (A25 to A27, A30, A31)
// =========================================================

use torchsnap_gadget_ui::Effect;

fn sends(calls: &[ViewCall]) -> Vec<ViewInput> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Send(_, input) => Some(input.clone()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn a_set_query_writes_the_field_after_the_prefix_without_routing_or_counting(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let routes = port.state().routes_asked;
    let counter = latest(&launcher, cx);
    port.state().stamps.clear();

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("2+".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=2+");
    assert_eq!(sends(&port.calls()), [ViewInput::Query("2+".into())]);
    assert_eq!(port.state().stamps, [None], "the echo carries no stamp");
    assert_eq!(latest(&launcher, cx), counter, "no interaction");
    assert_eq!(port.state().routes_asked, routes, "no route");
    launcher.read_with(cx, |launcher, _| {
        assert_eq!(
            launcher.view.as_ref().map(|open| open.query.as_str()),
            Some("2+")
        );
    });
}

/// The field shows a control character as a space. The view's query takes
/// the same text, so the field does not look edited and Escape clears it.
#[gpui::test]
fn a_set_query_with_a_control_character_leaves_escape_working(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("a\n".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "=a ");

    escape(cx);
    assert_eq!(field(&launcher, cx), "");
}

/// The same for the query an `open-view` brings, with the view's prefix in
/// the field and without one.
#[gpui::test]
fn an_open_view_with_a_control_character_in_its_query_leaves_escape_working(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);

    for (view, shown) in [("calc", "=a "), ("entry", "a ")] {
        open_from(&launcher, request(view, "a\n"), OpenOrigin::Shortcut, cx);
        assert_eq!(field(&launcher, cx), shown);

        escape(cx);
        assert_eq!(field(&launcher, cx), "", "{view}");
    }
}

/// The text the field shows for a control character is not the user's
/// typing.
#[gpui::test]
fn a_set_query_with_a_control_character_is_no_interaction(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let counter = latest(&launcher, cx);
    port.state().stamps.clear();

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::SetQuery("a\n".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=a ");
    assert_eq!(port.state().stamps, [None], "the echo carries no stamp");
    assert_eq!(latest(&launcher, cx), counter, "no interaction");
}

#[gpui::test]
fn a_set_query_then_a_select_of_one_call_both_apply(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![
                Effect::SetQuery("x".into()),
                Effect::Select("cherry".into()),
            ],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=x");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
}

#[gpui::test]
fn a_set_query_or_select_of_an_older_interaction_is_dropped(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    type_query(&launcher, "=a", cx);
    port.calls();
    let stale = stamp_of(&launcher, 1, cx);

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![
                Effect::SetQuery("x".into()),
                Effect::Select("cherry".into()),
            ],
            Origin::User(stale),
        ),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=a");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
    assert!(sends(&port.calls()).is_empty());
}

#[gpui::test]
fn a_select_of_a_key_the_view_does_not_show_leaves_the_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::Select("pear".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("result"));
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_only_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "=", "an unstamped close stays");

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stamp)),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

/// A typed view's `close` removes the prefix whatever Escape is set to:
/// the gadget's close never closes the launcher.
fn a_close_at_a_typed_view_removes_the_prefix_in(mode: EscapeMode, cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    set_escape_mode(&launcher, mode, cx);

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stamp)),
    );
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "", "{mode:?}");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_clears(cx: &mut TestAppContext) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Clear, cx);
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_clears_by_prefix(
    cx: &mut TestAppContext,
) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Prefix, cx);
}

#[gpui::test]
fn a_close_at_a_typed_view_removes_the_prefix_when_escape_closes(cx: &mut TestAppContext) {
    a_close_at_a_typed_view_removes_the_prefix_in(EscapeMode::Close, cx);
}

#[gpui::test]
fn a_close_in_the_middle_of_the_stack_goes_back_when_escape_closes(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Close, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.calls();

    port.deliver(
        2,
        view_update(2, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();

    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    assert_eq!(opened(&calls)[0].view, "entry", "the level below rebuilt");
}

#[gpui::test]
fn a_close_in_the_middle_of_the_stack_goes_back_without_or_with_a_stale_stamp(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    open_from(&launcher, request("other", ""), OpenOrigin::View, cx);
    port.calls();

    port.deliver(
        2,
        view_update(2, 1, None, vec![Effect::CloseView], Origin::Gadget),
    );
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(calls[0], ViewCall::Close(session(2)));
    assert_eq!(opened(&calls)[0].view, "entry", "the level below rebuilt");

    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        3,
        view_update(3, 1, None, vec![Effect::CloseView], Origin::User(stale)),
    );
    cx.run_until_parked();
    assert_eq!(field(&launcher, cx), "a", "back at the result list");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

#[gpui::test]
fn the_effects_after_one_that_replaced_the_view_are_dropped(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    open_from(&launcher, request("entry", ""), OpenOrigin::Results, cx);
    port.calls();

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::CloseView, Effect::ShowMessage("late".into())],
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();

    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        None
    );
}

#[gpui::test]
fn a_message_shows_unless_its_interaction_is_old(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);
    let footer = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| launcher.footer_text())
    };

    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("ticked".into())],
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(footer(&launcher, cx).as_deref(), Some("calculator: ticked"));

    type_query(&launcher, "=2", cx);
    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("old".into())],
            Origin::User(stale),
        ),
    );
    cx.run_until_parked();
    assert_ne!(footer(&launcher, cx).as_deref(), Some("calculator: old"));

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::ShowMessage("saved".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();
    assert_eq!(footer(&launcher, cx).as_deref(), Some("calculator: saved"));
}

#[gpui::test]
fn an_open_settings_opens_the_gadgets_section(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::shell::registry;
    use crate::shell::spec::{OpenRequest, WindowId};

    let opened: Rc<RefCell<Vec<OpenRequest>>> = Rc::default();
    let record = opened.clone();
    cx.update(|cx| {
        registry::register_opener(
            WindowId::Settings,
            move |request, _| {
                record.borrow_mut().push(request);
                Ok(())
            },
            cx,
        );
    });
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple"], cx);

    let stale = stamp_of(&launcher, 1, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::OpenSettings], Origin::User(stale)),
    );
    cx.run_until_parked();
    assert!(opened.borrow().is_empty());

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::OpenSettings], Origin::User(stamp)),
    );
    cx.run_until_parked();
    assert_eq!(
        *opened.borrow(),
        [OpenRequest::Settings {
            section: Some("calculator".into())
        }]
    );
}

/// After a view an action of the list asked for did not come up: the list
/// is back with its query, its rows and its selected row, and no level is
/// left to go back to.
fn assert_back_on_the_list(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    assert_eq!(field(launcher, cx), "a");
    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert!(launcher.stack.is_empty());
        assert_eq!(launcher.results.entries().len(), 3);
        assert_eq!(
            launcher.selected_entry().map(|entry| entry.title.as_str()),
            Some("beta")
        );
    });
}

#[gpui::test]
fn an_open_view_of_a_view_the_gadget_lacks_says_it_is_not_available(cx: &mut TestAppContext) {
    let port = Arc::new(ViewPort {
        missing: vec!["history".into()],
        ..Arc::into_inner(stack_port()).expect("the only handle")
    });
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("history", ""), OpenOrigin::Results, cx);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: this view is not available".to_owned())
    );
    assert_back_on_the_list(&launcher, cx);
}

#[gpui::test]
fn an_open_view_that_fails_in_the_gadget_goes_back_to_the_list_and_says_why(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    cx.simulate_keystrokes("down");
    open_from(&launcher, request("history", ""), OpenOrigin::Results, cx);

    port.deliver(
        1,
        ViewMessage::Failed {
            session: SessionId(1),
            reason: "no history".into(),
        },
    );
    cx.run_until_parked();

    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some("calculator: no history".to_owned())
    );
    assert_back_on_the_list(&launcher, cx);
}

/// The launcher as the app shows it, with `port` behind it.
fn shown_launcher(
    port: &Arc<ViewPort>,
    cx: &mut TestAppContext,
) -> (gpui::WindowHandle<Launcher>, torchsnap_platform::fake::Fake) {
    use crate::shell::registry;
    use crate::shell::spec::OpenRequest;

    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        crate::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::super::tests::test_settings(cx);
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
        registry::register::<Launcher>(cx);
    });
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("the launcher opens");
    let handle = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.activate_window())
            .expect("the window exists");
    });
    cx.run_until_parked();
    (handle, fake)
}

#[gpui::test]
fn a_shortcuts_view_shows_the_launcher_on_it_with_its_argument_and_query(cx: &mut TestAppContext) {
    let port = stack_port();
    let (handle, _fake) = shown_launcher(&port, cx);
    cx.update(session::hide);
    cx.run_until_parked();
    port.calls();

    cx.update(|cx| {
        super::super::show_with_view(
            gid("calculator"),
            torchsnap_gadget_ui::ViewRequest::named("entry")
                .argument("h7")
                .query("2"),
            cx,
        );
    });
    cx.run_until_parked();

    assert!(cx.update(|cx| session::is_visible(cx)));
    // The show came inside the fade-out, so the view is in a new window.
    let replacement = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
    assert_ne!(replacement, handle, "the fading window came back");
    let mut window = VisualTestContext::from_window(replacement.into(), cx);
    let launcher = replacement.root(&mut window).expect("the root view");
    let calls = port.calls();
    let open = &opened(&calls)[0];
    assert_eq!(
        (
            open.view.as_str(),
            open.argument.as_deref(),
            open.query.as_str()
        ),
        ("entry", Some("h7"), "2")
    );
    assert!(open.stamp.is_some());
    assert_eq!(field(&launcher, &mut window), "2");
    assert!(launcher.read_with(&window, |launcher, _| {
        matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Shortcut)
        )
    }));
}

#[gpui::test]
fn a_close_at_a_shortcut_view_dismisses_only_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = stack_port();
    let (handle, _fake) = shown_launcher(&port, cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    cx.update(|cx| {
        super::super::show_with_view(
            gid("calculator"),
            torchsnap_gadget_ui::ViewRequest::named("entry"),
            cx,
        );
    });
    window.run_until_parked();

    let stale = stamp_of(&launcher, 1, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::CloseView], Origin::User(stale)),
    );
    window.run_until_parked();
    assert!(
        cx.update(|cx| session::is_visible(cx)),
        "a stale close stays"
    );

    let stamp = stamp_of(&launcher, 0, &mut window);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::CloseView, Effect::Dismiss],
            Origin::User(stamp),
        ),
    );
    window.run_until_parked();
    assert!(!cx.update(|cx| session::is_visible(cx)));
}

#[gpui::test]
fn a_dismiss_of_the_latest_interaction_hides_the_launcher(cx: &mut TestAppContext) {
    let port = calc();
    let (handle, _fake) = shown_launcher(&port, cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    let stale = stamp_of(&launcher, 1, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::Dismiss], Origin::User(stale)),
    );
    window.run_until_parked();
    assert!(cx.update(|cx| session::is_visible(cx)));

    let stamp = stamp_of(&launcher, 0, &mut window);
    port.deliver(
        1,
        view_update(1, 1, None, vec![Effect::Dismiss], Origin::User(stamp)),
    );
    window.run_until_parked();
    assert!(!cx.update(|cx| session::is_visible(cx)));
}

// =========================================================
// Hiding ends the view's session (U9)
// =========================================================

/// The calculator's `=` view in a shown launcher behind a port that, as the
/// host does, refuses a second live session.
fn shown_calc(
    cx: &mut TestAppContext,
) -> (
    Arc<ViewPort>,
    gpui::WindowHandle<Launcher>,
    torchsnap_platform::fake::Fake,
) {
    let port = Arc::new(ViewPort {
        routes: vec![("=".into(), "calculator".into(), "calc".into())],
        one_live_session: true,
        ..ViewPort::default()
    });
    let (handle, fake) = shown_launcher(&port, cx);
    (port, handle, fake)
}

fn closes_of(calls: &[ViewCall]) -> usize {
    calls
        .iter()
        .filter(|call| matches!(call, ViewCall::Close(_)))
        .count()
}

#[gpui::test]
fn the_fading_launcher_keeps_its_card_and_view_and_closes_the_session_once_when_it_goes(
    cx: &mut TestAppContext,
) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.deliver(1, update(1, 1, Some(tree(&["4"])), None, None, 1));
    window.run_until_parked();
    port.calls();
    let card = window
        .debug_bounds("launcher-card")
        .expect("the card is drawn");

    cx.update(session::dismiss);
    window.run_until_parked();

    assert_eq!(
        closes_of(&port.calls()),
        0,
        "the session closed while the window still fades"
    );
    assert!(
        window.debug_bounds("view-area").is_some(),
        "the fading window dropped its view"
    );
    assert_eq!(
        window.debug_bounds("launcher-card"),
        Some(card),
        "the card changed its size while it fades"
    );

    cx.executor()
        .advance_clock(super::super::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
}

#[gpui::test]
fn a_show_during_the_fade_closes_the_views_session_once_before_the_new_window_opens_its_view(
    cx: &mut TestAppContext,
) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(session::hide);
    window.run_until_parked();
    assert_eq!(closes_of(&port.calls()), 0);
    cx.update(session::show);
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(closes_of(&calls), 1, "{calls:?}");
    assert_eq!(calls[0], ViewCall::Close(session(1)), "{calls:?}");

    // The removed window's release finds no view left to close.
    cx.executor()
        .advance_clock(super::super::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(closes_of(&port.calls()), 0);
}

#[gpui::test]
fn a_dismissed_view_opens_again_on_the_next_show(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    cx.update(session::dismiss);
    cx.executor()
        .advance_clock(super::super::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    cx.update(session::show);
    cx.run_until_parked();
    port.calls();
    let handle = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    assert_eq!(
        opened_query(&port.calls()),
        [("calc".into(), String::new())]
    );
    assert!(launcher.read_with(&window, |launcher, _| launcher.view.is_some()));
    assert_eq!(
        launcher.read_with(&window, |launcher, _| launcher.footer_text()),
        None
    );
}

#[gpui::test]
fn a_view_hidden_past_the_fade_opens_again_with_the_kept_query(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);

    cx.update(session::hide);
    cx.executor()
        .advance_clock(super::super::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert!(port.calls().contains(&ViewCall::Close(session(1))));
    cx.update(session::show);
    cx.run_until_parked();

    assert_eq!(opened_query(&port.calls()), [("calc".into(), "2".into())]);
}

#[gpui::test]
fn a_view_hidden_and_shown_within_the_fade_opens_again_in_a_new_window_with_the_kept_query(
    cx: &mut TestAppContext,
) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(session::hide);
    window.run_until_parked();
    cx.update(session::show);
    cx.run_until_parked();

    let calls = port.calls();
    assert_eq!(closes_of(&calls), 1, "{calls:?}");
    assert_eq!(opened_query(&calls), [("calc".into(), "2".into())]);
    let replacement = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
    assert_ne!(replacement, handle, "the fading window came back");
    let mut window = VisualTestContext::from_window(replacement.into(), cx);
    let launcher = replacement.root(&mut window).expect("the root view");
    assert_eq!(field(&launcher, &mut window), "=2");
    assert!(launcher.read_with(&window, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.session.id == SessionId(2))
    }));
}

#[gpui::test]
fn a_dismissed_view_shown_within_the_fade_opens_a_new_empty_launcher(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(session::dismiss);
    window.run_until_parked();
    cx.update(session::show);
    cx.run_until_parked();

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    let replacement = cx.update(|cx| session::launcher_window(cx).expect("the window is open"));
    let mut window = VisualTestContext::from_window(replacement.into(), cx);
    let launcher = replacement.root(&mut window).expect("the root view");
    assert_eq!(field(&launcher, &mut window), "");
    assert!(launcher.read_with(&window, |launcher, _| {
        launcher.view.is_none() && launcher.stack.is_empty()
    }));
}

#[gpui::test]
fn a_launcher_window_that_goes_without_a_hide_closes_its_views_session(cx: &mut TestAppContext) {
    use crate::shell::registry;
    use crate::shell::spec::WindowId;

    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);
    port.calls();
    drop(launcher);

    cx.update(|cx| registry::force_close(WindowId::Launcher, cx));
    cx.run_until_parked();

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
}

// =========================================================
// Confirming a destructive action (A32 to A34)
// =========================================================

/// A list keyed `books` of `books`, each opening and with a destructive
/// Delete; `subtitle` is what each row reads below its title.
fn trash_view(books: &[&str], subtitle: &str) -> Arc<ViewTree> {
    checked(rows_list(
        "books",
        books
            .iter()
            .map(|book| {
                list_entry(ListEntry {
                    subtitle: Some(Subtitle::Text(Line::sanitized(subtitle))),
                    actions: Actions::new()
                        .primary("Open", format!("open {book}"))
                        .delete(
                            torchsnap_ui_kit::Action::new(format!("delete {book}")).destructive(),
                        ),
                    ..ListEntry::new(*book, Line::sanitized(book))
                })
            })
            .collect(),
    ))
}

fn book_row(key: &str) -> String {
    format!("/books/{key}")
}

fn set_confirm_destructive(launcher: &Entity<Launcher>, on: bool, cx: &mut VisualTestContext) {
    launcher.update(cx, |_, cx| {
        let settings = session::services(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set::<torchsnap_base::settings::keys::ConfirmDestructive>(on, cx);
        });
    });
}

/// A launcher on `=` showing the books, painted and past any dwell, with
/// confirmations turned on.
fn on_trash<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    set_confirm_destructive(&launcher, true, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(trash_view(&["dune", "emma"], "paperback")),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

fn waiting(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, _| launcher.confirm.is_some())
}

fn announced(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| launcher.announcement_text())
}

#[gpui::test]
fn with_confirmations_off_a_destructive_slot_runs_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    set_confirm_destructive(&launcher, false, cx);

    press(cx, "cmd-backspace");

    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)]
    );
    assert!(!waiting(&launcher, cx));
}

#[gpui::test]
fn a_destructive_slot_asks_first_with_focus_on_the_action_button(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    let card = cx.debug_bounds("launcher-card");

    press(cx, "cmd-backspace");

    assert!(activations(&port.calls()).is_empty(), "nothing runs yet");
    assert!(waiting(&launcher, cx));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher
            .confirm
            .as_ref()
            .map(|waiting| waiting.question.target.clone())),
        Some(ConfirmTarget::ViewActionable {
            version: 1,
            path: book_row("dune"),
            shown: node_at(
                &trash_view(&["dune", "emma"], "paperback").tree,
                &book_row("dune")
            )
            .cloned()
            .expect("the tree holds dune"),
        }),
        "the question is about the actionable as it showed"
    );
    assert_eq!(
        cx.debug_bounds("launcher-card").map(|bounds| bounds.origin),
        card.map(|bounds| bounds.origin),
        "hiding the card from assistive technology moved it"
    );
    assert_eq!(
        area_height(cx),
        FULL_AREA,
        "the open dialog gives the two books the whole area"
    );
    assert!(action_focused(&launcher, cx));
    assert!(in_content(&launcher, cx), "the field's keys are off");
    assert_eq!(
        announced(&launcher, cx),
        None,
        "VoiceOver reads the focused button in its dialog"
    );
    assert!(
        cx.debug_bounds(torchsnap_ui::primitive::OVERLAY_DIALOG_SELECTOR)
            .is_some(),
        "the question is a dialog"
    );
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::CloseOverlay);
    assert_eq!(field(&launcher, cx), "=", "the key went to the overlay");
    let input_focused = launcher.update_in(cx, |launcher, window, cx| {
        launcher.snapshot(true, window, cx).input_focused
    });
    assert!(!input_focused, "the control snapshot says where focus is");
}

#[gpui::test]
fn return_runs_the_actionables_action_in_the_painted_tree_with_a_fresh_stamp(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    // A timer's tick sends the same actionable in a newer tree.
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(trash_view(&["dune", "emma"], "paperback")),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    let before = latest(&launcher, cx);

    press_and_release(cx, "enter");

    assert_eq!(
        activations(&port.calls()),
        [(2, book_row("dune"), Slot::Delete)],
        "the host dropped the table of the version the overlay opened on"
    );
    assert!(
        latest(&launcher, cx) > before,
        "the confirmation is an interaction"
    );
    assert!(!waiting(&launcher, cx));
    assert_eq!(announced(&launcher, cx), None);
}

#[gpui::test]
fn a_click_on_the_confirmations_backdrop_runs_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    let backdrop = cx
        .debug_bounds(torchsnap_ui::primitive::OVERLAY_SCRIM_SELECTOR)
        .expect("the overlay is drawn");
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    let room = cx.debug_bounds("view-area").expect("the room is drawn");
    assert_eq!(backdrop, card, "the backdrop covers the search row too");

    // Where the first book's row lies, then the field, under the backdrop.
    for at in [
        room.origin + gpui::point(gpui::px(24.), gpui::px(12.)),
        card.origin + gpui::point(gpui::px(120.), gpui::px(24.)),
    ] {
        cx.simulate_click(at, gpui::Modifiers::none());
        cx.run_until_parked();
    }

    assert!(activations(&port.calls()).is_empty());
    assert!(waiting(&launcher, cx), "only the buttons answer");
    assert!(!field_focused(&launcher, cx), "the field took the click");
}

#[gpui::test]
fn a_click_on_an_actionable_while_the_confirmation_waits_runs_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    click(&launcher, (1, 1), "view:1/books/emma", cx);

    assert!(activations(&port.calls()).is_empty());
    assert!(waiting(&launcher, cx));
    assert_eq!(selected(&launcher, cx).as_deref(), Some("dune"));
}

#[gpui::test]
fn while_a_confirmation_waits_the_footer_names_only_escapes_cancel(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    let footer = launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher.view_footer(in_content, Some(window), cx)
    });

    assert_eq!(footer.primary, None);
    let labels: Vec<&str> = footer
        .hints
        .iter()
        .map(|hint| hint.label.as_str())
        .collect();
    assert_eq!(
        labels,
        ["Cancel"],
        "a slot key under the question does nothing"
    );
}

#[gpui::test]
fn escape_cancels_the_confirmation_without_running(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    escape(cx);

    assert!(!waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(field(&launcher, cx), "=", "Escape only closed the overlay");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
    assert!(field_focused(&launcher, cx), "focus went back to the field");
}

#[gpui::test]
fn cancel_hands_focus_to_the_field_also_when_a_control_of_the_card_had_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notices = vec![clipboard_notice()];
        cx.notify();
    });
    cx.run_until_parked();
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached the notice");

    press(cx, "cmd-backspace");
    assert!(action_focused(&launcher, cx));
    tab(cx);
    assert!(cancel_focused(&launcher, cx));
    press_and_release(cx, "enter");

    assert!(!waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());
    assert!(field_focused(&launcher, cx), "focus went to the field");
}

#[gpui::test]
fn tab_shift_tab_and_the_arrows_walk_only_the_confirmations_two_buttons(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    // The action's button has focus, Cancel sits before it.
    let walk = [
        ("tab", false),
        ("tab", true),
        ("shift-tab", false),
        ("right", true),
        ("down", false),
        ("up", true),
        ("left", false),
    ];
    for (key, on_action) in walk {
        press_and_draw(cx, key);
        assert_eq!(action_focused(&launcher, cx), on_action, "after {key}");
        assert_eq!(cancel_focused(&launcher, cx), !on_action, "after {key}");
        assert_eq!(
            selected(&launcher, cx).as_deref(),
            Some("dune"),
            "after {key}"
        );
    }
    assert!(waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_held_return_does_not_confirm(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    assert!(action_focused(&launcher, cx));

    // The key that opened the question repeats onto its preselected
    // button, then comes up.
    let enter = gpui::Keystroke::parse("enter").expect("a valid key");
    for _ in 0..3 {
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: enter.clone(),
            is_held: true,
            prefer_character_input: false,
        });
    }
    cx.simulate_event(gpui::KeyUpEvent { keystroke: enter });
    cx.run_until_parked();

    assert!(
        activations(&port.calls()).is_empty(),
        "the repeat confirmed"
    );
    assert!(waiting(&launcher, cx));

    press_and_release(cx, "enter");
    assert_eq!(
        activations(&port.calls()).len(),
        1,
        "a fresh press confirms"
    );
}

#[gpui::test]
fn focus_lost_while_the_confirmation_waits_goes_to_its_action_button(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    // A handle no frame draws stands for a focused control that left.
    let gone = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| window.focus(&gone, cx));
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }

    assert!(waiting(&launcher, cx));
    assert!(action_focused(&launcher, cx));
}

#[gpui::test]
fn a_tree_that_takes_the_actionable_away_or_changes_it_closes_the_overlay_unanswered(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(trash_view(&["emma"], "paperback")),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert!(!waiting(&launcher, cx), "the actionable went");

    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx), "asks again for emma");
    port.deliver(
        1,
        view_update(
            1,
            3,
            Some(trash_view(&["emma"], "hardcover")),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert!(!waiting(&launcher, cx), "the actionable reads otherwise");
    assert!(activations(&port.calls()).is_empty());
}

/// The version of the tree the launcher painted last.
fn painted_version(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<u64> {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.painted.as_ref().map(|(version, _)| *version))
    })
}

#[gpui::test]
fn a_question_asked_on_the_painted_tree_ends_when_a_newer_tree_that_changes_the_actionable_is_painted(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    set_confirm_destructive(&launcher, true, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(emptying_view("paperback")),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    // A tree that changes the actionable arrives, and the click comes
    // before the frame that paints it: the question is about the painted
    // tree's actionable.
    launcher.update_in(cx, |launcher, window, cx| {
        let changed = view_update(
            1,
            2,
            Some(emptying_view("hardcover")),
            Vec::new(),
            Origin::Launcher,
        );
        launcher.apply_view_message(SessionId(1), changed, window, cx);
        let painted = launcher.view.as_ref().and_then(|open| open.painted.clone());
        assert_eq!(painted.map(|(version, _)| version), Some(1), "no frame yet");
        launcher.click_view_actionable(
            SessionId(1),
            1,
            "view:1/books/dune",
            Slot::Primary,
            window,
            cx,
        );
        assert!(launcher.confirm.is_some(), "the question opened");
    });
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    assert_eq!(painted_version(&launcher, cx), Some(2));
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.click_confirm(window, cx)
    });
    cx.run_until_parked();

    assert!(
        activations(&port.calls()).is_empty(),
        "the confirmation ran the changed actionable's action"
    );
    assert!(!waiting(&launcher, cx), "the question ended unanswered");
}

/// One book keyed `dune` whose primary empties it for good, under
/// `subtitle`.
fn emptying_view(subtitle: &str) -> Arc<ViewTree> {
    let mut actions = Actions::new();
    actions.primary =
        Some(torchsnap_ui_kit::Action::labeled("Empty", "empty dune".to_owned()).destructive());
    checked(rows_list(
        "books",
        vec![list_entry(ListEntry {
            subtitle: Some(Subtitle::Text(Line::sanitized(subtitle))),
            actions,
            ..ListEntry::new("dune", Line::sanitized("dune"))
        })],
    ))
}

#[gpui::test]
fn a_tick_tree_that_leaves_the_actionable_unchanged_keeps_the_overlay(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(trash_view(&["dune", "emma", "ulysses"], "paperback")),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert!(waiting(&launcher, cx));
}

#[gpui::test]
fn the_confirm_button_runs_the_action_and_cancel_runs_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    launcher.update(cx, |launcher, cx| launcher.cancel_confirmation(cx));
    cx.run_until_parked();
    assert!(!waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());

    press(cx, "cmd-backspace");
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.click_confirm(window, cx)
    });
    cx.run_until_parked();
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_click_on_the_confirmations_buttons_answers_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    let click_on = |key: &'static str, cx: &mut VisualTestContext| {
        let button = cx.debug_bounds(key).expect("the button is drawn");
        cx.simulate_click(button.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    };
    press(cx, "cmd-backspace");
    click_on("cancel", cx);
    assert!(!waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());

    press(cx, "cmd-backspace");
    click_on("confirm", cx);
    assert!(!waiting(&launcher, cx));
    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)]
    );
}

#[gpui::test]
fn while_the_overlay_waits_arrows_and_page_keys_leave_the_selection_and_a_new_query_ends_it(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    for key in ["down", "pagedown", "pageup", "up"] {
        press(cx, key);
        assert_eq!(selected(&launcher, cx).as_deref(), Some("dune"), "{key}");
    }
    assert!(waiting(&launcher, cx));

    type_query(&launcher, "=d", cx);
    assert!(!waiting(&launcher, cx));
    assert!(activations(&port.calls()).is_empty());
}

#[gpui::test]
fn a_view_without_a_tree_is_no_empty_result_list_to_announce(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=2", cx);
    assert_eq!(
        announced(&launcher, cx),
        None,
        "the view is no empty result list"
    );
}

// =========================================================
// What assistive technology hears (A35 to A37, A39)
// =========================================================

fn active(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .input
            .read(cx)
            .exposed_active_option()
            .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
    })
}

#[gpui::test]
fn the_field_names_the_selected_row_with_its_place(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(active(&launcher, cx).as_deref(), Some("4 (1/4)"));
    press(cx, "down");
    assert_eq!(active(&launcher, cx).as_deref(), Some("apple (2/4)"));
}

#[gpui::test]
fn the_snapshot_names_the_view_that_shows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    let snapshot = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, cx| launcher.snapshot_with(true, true, cx))
    };
    assert_eq!(snapshot(&launcher, cx).gadget_view, None);

    type_query(&launcher, "=2", cx);
    let shown = snapshot(&launcher, cx).gadget_view.expect("the view shows");
    assert_eq!(
        (shown.gadget_id.as_str(), shown.view.as_str(), shown.title),
        ("calculator", "calc", None)
    );

    type_query(&launcher, "2", cx);
    assert_eq!(snapshot(&launcher, cx).gadget_view, None);
}

// ---- a long list ----

/// The letters `l0` to `l9999` in a list keyed `letters`, of which the
/// tree holds `start..start + count`, each pasting itself.
fn letters_tree(start: u32, count: u32) -> (Arc<ViewTree>, bool) {
    (checked(letters_list(start, count)), true)
}

/// The list of [`letters_tree`] before the host takes it.
fn letters_list(start: u32, count: u32) -> Tree {
    let rows = (start..start + count)
        .map(|n| {
            let key = format!("l{n}");
            row(
                &key,
                &key,
                Actions::new().primary("Paste", format!("paste {key}")),
            )
        })
        .collect();
    let mut letters = rows_list("letters", rows);
    if let Primitive::VirtualList(props) = &mut letters {
        props.offset = start;
        props.total = 10_000;
    }
    letters
}

/// The excerpts the launcher asked for since the last look.
fn excerpts_asked(port: &ViewPort) -> Vec<CollectionExcerpt> {
    port.calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Excerpt(_, excerpt) => Some(excerpt),
            _ => None,
        })
        .collect()
}

/// A launcher on `=` with the first 50 letters held, laid out.
fn on_letters<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, letters_tree(0, 50), 0));
    settle(cx);
    (launcher, cx)
}

/// The selected row of the active list or grid, by its index in the
/// whole collection.
fn selected_index(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<u32> {
    launcher.read_with(cx, |launcher, _| {
        let keyboard = &launcher.view.as_ref()?.keyboard;
        let stop = keyboard.keyboard.active()?;
        let torchsnap_ui_kit::stops::Stop::Collection(collection) =
            &keyboard.keyboard.stops()[stop]
        else {
            return None;
        };
        keyboard
            .keyboard
            .selected_rows()
            .get(collection.path.as_str())
            .copied()
    })
}

/// The rows of the collection at `path` the last frame showed.
fn visible(
    launcher: &Entity<Launcher>,
    path: &str,
    cx: &mut VisualTestContext,
) -> std::ops::Range<u32> {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.report.collection(path))
            .map(|frame| frame.visible)
            .expect("the collection was drawn")
    })
}

/// Presses Down until the active list selects row `index`, drawing each
/// frame, so the list scrolls along as the user's arrow would move it.
fn arrow_down_to(index: u32, launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    while selected_index(launcher, cx).is_some_and(|at| at < index) {
        press(cx, "down");
        settle(cx);
    }
    assert_eq!(selected_index(launcher, cx), Some(index));
}

#[gpui::test]
fn moving_near_the_held_edge_asks_once_for_an_excerpt_around_what_shows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    assert!(
        excerpts_asked(&port).is_empty(),
        "the top of the list is held"
    );

    arrow_down_to(49, &launcher, cx);

    let asked = excerpts_asked(&port);
    let [excerpt] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };
    assert_eq!(excerpt.key_path, "letters");
    assert!(excerpt.start <= excerpt.visible.start, "{excerpt:?}");
    assert!(
        excerpt.start + excerpt.count >= excerpt.visible.end,
        "{excerpt:?}"
    );
    assert_eq!(
        excerpt.count,
        3 * excerpt.visible.len() as u32,
        "a page on each side"
    );
    // The arrow brings the row in flush with the list's bottom edge, so it
    // is the last row in view.
    assert_eq!(
        excerpt.selected,
        Some(format!("l{}", excerpt.visible.end - 1)),
        "the ask names the row selected then, which the arrow brought in at the bottom: {excerpt:?}"
    );

    // The same visible rows ask nothing again until a tree answers.
    settle(cx);
    assert!(excerpts_asked(&port).is_empty());
}

/// Presses PageDown until the active list selects a row past the 50 the
/// first excerpt holds.
fn page_past_the_excerpt(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u32 {
    for _ in 0..50 {
        if let Some(index) = selected_index(launcher, cx).filter(|index| *index >= 50) {
            return index;
        }
        press(cx, "pagedown");
        settle(cx);
    }
    panic!("PageDown never left the excerpt");
}

#[gpui::test]
fn a_row_the_tree_does_not_hold_is_selected_by_its_place_and_binds_when_its_excerpt_arrives(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    let place = page_past_the_excerpt(&launcher, cx);
    assert_eq!(selected(&launcher, cx), None, "the row has no key yet");
    port.calls();
    press(cx, "enter");
    assert!(
        activations(&port.calls()).is_empty(),
        "a row not held runs nothing"
    );

    port.deliver(1, tree_update(1, 2, letters_tree(place - 10, 50), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx),
        Some(format!("l{place}")),
        "the excerpt holds the row now"
    );
}

#[gpui::test]
fn an_excerpt_that_no_longer_holds_the_selected_item_keeps_its_place_and_tells_nothing(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    press(cx, "down down down down down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("l5"));
    port.calls();

    port.deliver(1, tree_update(1, 2, letters_tree(100, 50), 0));
    cx.run_until_parked();
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    assert_eq!(selected_index(&launcher, cx), Some(5));
    assert!(
        selections(&port).is_empty(),
        "an excerpt move tells the view nothing"
    );

    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("Loading (6/10000)"),
        "the item outside the excerpt keeps an option at its place"
    );

    press(cx, "down");
    assert_eq!(
        selected_index(&launcher, cx),
        Some(6),
        "the arrow moves from the item's place"
    );
}

#[gpui::test]
fn a_tree_of_an_older_query_asks_for_no_excerpt(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    type_query(&launcher, "=l7", cx);
    port.calls();
    // The tree answers the query before "l7", and the rows it shows are
    // far from the ones it holds.
    port.deliver(1, tree_update(1, 2, letters_tree(5_000, 50), 0));
    settle(cx);
    assert!(
        visible(&launcher, "view:1/letters", cx).end < 5_000,
        "the rows in view are not held"
    );
    assert!(excerpts_asked(&port).is_empty());
}

#[gpui::test]
fn after_a_short_excerpt_the_next_ask_starts_at_the_first_visible_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    arrow_down_to(49, &launcher, cx);
    let asked = excerpts_asked(&port);
    let [first] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };

    // The gadget sends fewer rows than asked, ending above the last row
    // in view.
    let delivered = first.visible.start + 2 - first.start;
    port.deliver(
        1,
        tree_update(1, 2, letters_tree(first.start, delivered), 0),
    );
    settle(cx);

    let asked = excerpts_asked(&port);
    let [second] = &asked[..] else {
        panic!("one ask after the short excerpt: {asked:?}");
    };
    assert_eq!(
        second.start, second.visible.start,
        "the ask starts at the first visible row, with no page above"
    );
    assert!(second.start > first.start);
    assert_eq!(second.count, first.count, "with the same count");

    port.deliver(
        1,
        tree_update(1, 3, letters_tree(second.start, second.count), 0),
    );
    settle(cx);
    let shown = visible(&launcher, "view:1/letters", cx);
    assert!(
        second.start <= shown.start && shown.end <= second.start + second.count,
        "every row in view arrived within two calls: {shown:?}"
    );
}

#[gpui::test]
fn a_list_whose_excerpt_holds_every_item_asks_for_no_excerpt(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let fruit: Vec<String> = (0..60).map(|n| format!("f{n}")).collect();
    let fruit: Vec<&str> = fruit.iter().map(String::as_str).collect();
    port.deliver(1, tree_update(1, 1, calc_tree(&fruit, false), 0));
    settle(cx);

    arrow_down_to(60, &launcher, cx);

    assert!(excerpts_asked(&port).is_empty());
}

#[gpui::test]
fn the_page_and_cell_keys_before_the_first_tree_leave_the_selection_unset(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.calls();
    assert_eq!(selected(&launcher, cx), None);

    press(cx, "pagedown");
    press(cx, "pageup");
    let stamp = stamp_of(&launcher, 0, cx);
    for step in [ViewSelectionMove::Left, ViewSelectionMove::Right] {
        launcher.update(cx, |launcher, cx| {
            launcher.move_view_selection(step, stamp, None, cx)
        });
    }

    assert_eq!(selected(&launcher, cx), None);
    assert!(
        sends(&port.calls()).is_empty(),
        "a move to nowhere tells the view nothing"
    );
}

// =========================================================
// A grid (A5)
// =========================================================

use super::super::actions::LEFT_RIGHT_TAKEN;

/// A grid keyed `emoji` of `count` square cells of 60 points or more,
/// `e0` and on, each copying itself.
fn grid_tree(count: usize) -> (Arc<ViewTree>, bool) {
    let cells: Vec<_> = (0..count)
        .map(|n| {
            let key = format!("e{n}");
            row(
                &key,
                &key,
                Actions::new().primary("Copy", format!("copy {key}")),
            )
        })
        .collect();
    let grid = torchsnap_ui_kit::components::grid(torchsnap_ui_kit::components::Grid::new(
        "emoji",
        Line::sanitized("Emoji"),
        60.0,
        1.0,
        cells,
    ));
    (checked(grid), true)
}

/// A launcher on `=` showing [`grid_tree`], laid out, and the number of
/// columns its grid has.
fn on_grid<'a>(
    port: &Arc<ViewPort>,
    count: usize,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext, u32) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, grid_tree(count), 0));
    settle(cx);
    let columns = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.report.collection("view:1/emoji"))
            .map(|frame| frame.columns)
            .expect("the grid was laid out")
    });
    assert!(columns >= 4, "the card fits a few columns: {columns}");
    (launcher, cx, columns)
}

#[gpui::test]
fn arrows_move_through_a_grid_by_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 3 * 20, cx);
    let cell = |n: u32| Some(format!("e{n}"));
    assert_eq!(selected(&launcher, cx), cell(0));

    press(cx, "left");
    assert_eq!(selected(&launcher, cx), cell(0), "left of the first cell");
    press(cx, "right");
    assert_eq!(selected(&launcher, cx), cell(1));
    press(cx, "down");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns + 1),
        "down keeps the column"
    );
    press(cx, "left left");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns - 1),
        "left crosses into the row above"
    );
    press(cx, "up");
    assert_eq!(
        selected(&launcher, cx),
        cell(columns - 1),
        "up from the first row stays"
    );
}

#[gpui::test]
fn down_stays_on_a_grids_last_row(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 0, cx);
    port.deliver(1, tree_update(1, 2, grid_tree(3 * columns as usize), 0));
    settle(cx);
    press(cx, "down down down");
    assert_eq!(
        selected(&launcher, cx),
        Some(format!("e{}", 2 * columns)),
        "down stays on the last row"
    );
}

#[gpui::test]
fn a_page_key_in_a_grid_keeps_the_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 400, cx);
    press(cx, "right right right pagedown");

    let key = selected(&launcher, cx).expect("a cell is selected");
    let index: u32 = key[1..].parse().expect("a cell key");
    assert!(index > 3, "the page moved: {key}");
    assert_eq!(index % columns, 3, "the column stayed: {key}");
}

#[gpui::test]
fn a_grid_of_columns_takes_left_and_right_from_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, _) = on_grid(&port, 30, cx);
    let context = launcher.update_in(cx, |launcher, window, _| launcher.key_context(window));
    assert!(context.contains(LEFT_RIGHT_TAKEN));
}

#[gpui::test]
fn a_list_leaves_left_and_right_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    let context = launcher.update_in(cx, |launcher, window, _| launcher.key_context(window));
    assert!(!context.contains(LEFT_RIGHT_TAKEN), "a list has one column");

    press(cx, "right");

    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("l0"),
        "right moved a list's selection instead of the caret"
    );
}

#[gpui::test]
fn a_cell_is_spoken_with_its_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, columns) = on_grid(&port, 60, cx);
    press(cx, "down right right right");

    assert_eq!(
        active(&launcher, cx),
        Some(format!(
            "e{}, row 2, column 4 ({}/60)",
            columns + 3,
            columns + 4
        ))
    );
}

#[gpui::test]
fn a_grid_and_a_list_give_the_card_the_same_height(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx, _) = on_grid(&port, 200, cx);
    let with_grid = launcher.read_with(cx, |launcher, _| launcher.window_height());

    port.deliver(1, tree_update(1, 2, letters_tree(0, 50), 0));
    settle(cx);

    let with_list = launcher.read_with(cx, |launcher, _| launcher.window_height());
    assert_eq!(with_grid, with_list);
}

// =========================================================
// Focus and the keys that follow it (part C)
// =========================================================

use gpui::Focusable as _;

fn field_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.input.focus_handle(cx).is_focused(window)
    })
}

/// Whether the confirmation's buttons have the focus with the one that
/// answers `answer` selected.
fn answer_focused(
    launcher: &Entity<Launcher>,
    answer: crate::windows::launcher::confirm::Answer,
    cx: &mut VisualTestContext,
) -> bool {
    launcher.update_in(cx, |launcher, window, _| {
        launcher.confirm.as_ref().is_some_and(|waiting| {
            waiting.keys.focused(window) && waiting.keys.selected() == Some(answer)
        })
    })
}

fn action_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    answer_focused(
        launcher,
        crate::windows::launcher::confirm::Answer::Confirm,
        cx,
    )
}

fn cancel_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    answer_focused(
        launcher,
        crate::windows::launcher::confirm::Answer::Cancel,
        cx,
    )
}

/// Presses `key` and draws the frames a focus move asks for.
fn press_and_draw(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// Tabs once and draws the frames the focus move asks for.
fn tab(cx: &mut VisualTestContext) {
    press_and_draw(cx, "tab");
}

fn in_content(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.content_focused(window, cx)
    })
}

/// The tab stop of the view that has the keyboard focus, by its path.
fn focused_stop(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.update_in(cx, |launcher, window, _| {
        match launcher
            .view
            .as_ref()?
            .keyboard
            .report
            .focused_stop(window)?
        {
            FocusedStop::Stop(path) => Some(path.to_string()),
            FocusedStop::Link { path, index } => Some(format!("{path}#{index}")),
        }
    })
}

use torchsnap_ui::primitive::report::FocusedStop;

/// The calculator's view under a notice with Open and Dismiss buttons.
fn calc_with_notice<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = on_fruit(port, false, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notices = vec![clipboard_notice()];
        cx.notify();
    });
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn tab_walks_the_notices_buttons_and_the_views_stops_and_comes_back_to_the_field(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    assert!(field_focused(&launcher, cx));

    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached a notice button");
    assert_eq!(focused_stop(&launcher, cx), None, "not yet the view");
    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/fruit"),
        "after the notice's two buttons, the list"
    );
    tab(cx);
    assert!(
        field_focused(&launcher, cx),
        "the walk came back to the field"
    );

    press_and_draw(cx, "shift-tab");
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/fruit"),
        "Shift+Tab reached the last stop"
    );
}

#[gpui::test]
fn tab_with_no_other_control_stays_on_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![text("Nothing to pick")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    tab(cx);
    assert!(field_focused(&launcher, cx));
    press_and_draw(cx, "shift-tab");
    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn return_on_a_focused_notice_button_runs_nothing_of_the_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    port.calls();
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));
    assert_eq!(focused_stop(&launcher, cx), None, "a notice button");

    cx.simulate_keystrokes("enter");

    assert!(
        activations(&port.calls()).is_empty(),
        "the selected row ran"
    );
}

#[gpui::test]
fn the_arrows_leave_the_selection_alone_while_a_notice_button_has_focus(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    let before = selected(&launcher, cx);
    tab(cx);

    cx.simulate_keystrokes("down down pagedown up");

    assert_eq!(selected(&launcher, cx), before);
}

#[gpui::test]
fn escape_from_a_control_of_the_card_only_takes_focus_back_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    type_query(&launcher, "=12", cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    cx.simulate_keystrokes("escape");

    assert!(field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=12", "the query stayed");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

#[gpui::test]
fn the_escape_labels_say_back_to_search_while_a_control_of_the_card_has_focus(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    type_query(&launcher, "=12", cx);
    let escape_hint = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.update_in(cx, |launcher, window, cx| {
            let in_content = launcher.content_focused(window, cx);
            launcher.escape_hint(in_content, None, cx)
        })
    };
    assert_eq!(escape_hint(&launcher, cx), "Clear");

    tab(cx);
    assert_eq!(escape_hint(&launcher, cx), "Back to search");

    cx.simulate_keystrokes("escape");
    assert_eq!(escape_hint(&launcher, cx), "Clear");
}

#[gpui::test]
fn a_focused_button_that_leaves_the_card_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    launcher.update(cx, |launcher, cx| {
        launcher.notices.clear();
        cx.notify();
    });
    cx.run_until_parked();

    assert!(field_focused(&launcher, cx));
    let before = selected(&launcher, cx);
    cx.simulate_keystrokes("down");
    assert_ne!(selected(&launcher, cx), before, "the arrows work again");
}

/// Presses and releases `key`, as the platform reports a key press. GPUI
/// turns Return and Space into a focused button's click on the release;
/// `simulate_keystrokes` sends only the press.
fn press_and_release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[gpui::test]
fn return_and_space_press_the_focused_buttons_of_the_confirmation(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));

    // Focus opens on the action; Cancel is one Tab away.
    tab(cx);
    assert!(cancel_focused(&launcher, cx), "Tab reached Cancel");
    press_and_release(cx, "enter");
    assert!(!waiting(&launcher, cx), "Return pressed Cancel");
    assert!(activations(&port.calls()).is_empty(), "Return confirmed");

    press(cx, "cmd-backspace");
    press_and_release(cx, "space");
    assert_eq!(
        activations(&port.calls()).len(),
        1,
        "Space pressed the action's button"
    );
}

#[gpui::test]
fn the_delete_key_with_a_control_of_the_card_focused_asks_and_return_confirms(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notices = vec![clipboard_notice()];
        cx.notify();
    });
    cx.run_until_parked();
    tab(cx);
    assert!(in_content(&launcher, cx));

    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));
    assert!(
        action_focused(&launcher, cx),
        "the confirmation took focus to its action"
    );

    press_and_release(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
    assert!(field_focused(&launcher, cx), "focus went to the field");
}

#[gpui::test]
fn a_click_on_a_view_row_leaves_the_arrows_to_the_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    let apple = cx.debug_bounds("apple").expect("the row is drawn");
    cx.simulate_click(apple.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

// =========================================================
// Markdown links
// =========================================================

/// A heading's link, 0, and a link at the start of a paragraph, 1.
const LINKS: &str = "# [Top](https://example.com/top)\n\n[next](https://example.com/n) after";

/// The UI tree path of the markdown of [`link_view`].
const NOTES: &str = "/#0/notes/#0";

/// A row keyed `result` titled `result` with a Copy action, above the
/// markdown of [`LINKS`] in a `div` keyed `notes`.
fn link_view(result: &str) -> Arc<ViewTree> {
    use torchsnap_ui_kit::primitives::MarkdownProps;

    let markdown = Tree::from(MarkdownProps {
        source: Block::sanitized(LINKS),
    });
    checked(column(vec![
        pane(rows_list(
            "fruit",
            vec![row(
                "result",
                result,
                Actions::new().primary("Copy", "copy".to_owned()),
            )],
        )),
        keyed("notes", markdown),
    ]))
}

fn opened_links(calls: &[ViewCall]) -> Vec<(u64, String, usize)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::OpenLink {
                version,
                path,
                index,
                ..
            } => Some((*version, path.clone(), *index)),
            _ => None,
        })
        .collect()
}

/// Clicks the start of the markdown's paragraph, where its second link is.
fn click_second_link(cx: &mut VisualTestContext) {
    let paragraph = cx
        .debug_bounds("markdown-paragraph")
        .expect("the paragraph is drawn");
    cx.simulate_click(
        paragraph.origin + gpui::point(gpui::px(3.), gpui::px(4.)),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
}

/// The launcher on the link view, its first tree painted.
fn on_link_view(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    paint_link_view(&port, &launcher, cx);
    (port, launcher, cx)
}

/// Opens the link view on `launcher` over `port` and paints its first
/// tree.
fn paint_link_view(port: &ViewPort, launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    type_query(launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(link_view("4")), None, None, 0));
    settle(cx);
}

/// A [`ViewPort`] that leaves the link, dismiss and excerpt hooks of
/// [`LauncherPort`] at their defaults.
struct DefaultViewHooks(Arc<ViewPort>);

impl LauncherPort for DefaultViewHooks {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.0.search(query, sink)
    }

    fn execute(
        &self,
        entry: &EntryRef,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.0.execute(entry, slot, stamp)
    }

    fn execute_inline(
        &self,
        owner: &GadgetId,
        key: &str,
        serial: u64,
        slot: Slot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.0.execute_inline(owner, key, serial, slot, stamp)
    }

    fn icon_bytes(&self, icon: &Icon) -> Option<IconBytes> {
        self.0.icon_bytes(icon)
    }

    fn route(&self, query: &str) -> Route {
        self.0.route(query)
    }

    fn view_prefix(&self, gadget: &GadgetId, view: &str) -> Option<String> {
        self.0.view_prefix(gadget, view)
    }

    fn open_view(
        &self,
        gadget: &GadgetId,
        request: OpenView,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        self.0.open_view(gadget, request, sink)
    }

    fn send(
        &self,
        session: &ViewSession,
        input: ViewInput,
        stamp: Option<UserStamp>,
    ) -> Option<u64> {
        self.0.send(session, input, stamp)
    }

    fn activate(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        slot: Slot,
        activation: UserActivation,
    ) -> bool {
        self.0.activate(session, version, path, slot, activation)
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.0.report_painted(session, version);
    }

    fn close(&self, session: &ViewSession) {
        self.0.close(session);
    }
}

#[gpui::test]
fn a_link_click_on_a_port_without_link_handling_is_dropped_and_logged(cx: &mut TestAppContext) {
    let inner = calc();
    let (launcher, cx) = launcher_over(Arc::new(DefaultViewHooks(inner.clone())), cx);
    paint_link_view(&inner, &launcher, cx);
    inner.calls();

    let records = crate::test_support::log_capture::logged_during(|| click_second_link(cx));

    assert!(opened_links(&inner.calls()).is_empty());
    let dropped: Vec<&str> = records
        .iter()
        .map(|record| record.message.as_str())
        .filter(|message| message.contains("the host did not open link"))
        .collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(
        dropped[0].contains(&format!("link 1 of {NOTES}")),
        "{dropped:?}"
    );
}

#[gpui::test]
fn a_click_on_a_link_asks_the_host_to_open_it_by_its_path_and_index_in_the_painted_tree(
    cx: &mut TestAppContext,
) {
    let (port, _launcher, cx) = on_link_view(cx);
    click_second_link(cx);
    let calls = port.calls();
    assert_eq!(opened_links(&calls), [(1, NOTES.to_owned(), 1)]);
    assert!(
        activations(&calls).is_empty(),
        "the link runs no actionable"
    );
}

#[gpui::test]
fn a_link_waits_out_the_dwell_of_a_change_the_user_did_not_make(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    // The view changes the selected row on its own.
    port.deliver(
        1,
        view_update(1, 2, Some(link_view("5")), Vec::new(), Origin::Gadget),
    );
    settle(cx);

    cx.executor()
        .advance_clock(CHANGE_DELAY - Duration::from_millis(1));
    click_second_link(cx);
    assert!(opened_links(&port.calls()).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    click_second_link(cx);
    assert_eq!(opened_links(&port.calls()), [(2, NOTES.to_owned(), 1)]);
}

#[gpui::test]
fn a_link_click_of_a_session_that_is_no_longer_shown_opens_nothing(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    let shown = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().expect("a view").session.id.0
    });

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link(SessionId(shown + 1), 1, NOTES, 1, None, cx)
    });
    assert!(
        opened_links(&port.calls()).is_empty(),
        "an older session's click ran"
    );

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link(SessionId(shown), 1, NOTES, 1, None, cx)
    });
    assert_eq!(opened_links(&port.calls()).len(), 1);
}

/// The link view with a confirmation waiting on its row.
fn link_view_asking(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let (port, launcher, cx) = on_link_view(cx);
    launcher.update(cx, |launcher, cx| {
        let tree = link_view("4");
        let path = "/#0/#0/fruit/result";
        launcher.ask(
            Confirmation {
                slot: Slot::Delete,
                label: "Delete".into(),
                title: "4".into(),
                target: ConfirmTarget::ViewActionable {
                    version: 1,
                    path: path.into(),
                    shown: node_at(&tree.tree, path)
                        .cloned()
                        .expect("the tree holds the row"),
                },
            },
            cx,
        );
    });
    cx.run_until_parked();
    port.calls();
    (port, launcher, cx)
}

#[gpui::test]
fn tab_and_return_under_a_waiting_confirmation_open_no_link(cx: &mut TestAppContext) {
    let (port, launcher, cx) = link_view_asking(cx);

    for _ in 0..3 {
        tab(cx);
        press_and_release(cx, "enter");
        // Return on Cancel ends the question; ask again for the next lap.
        if !waiting(&launcher, cx) {
            break;
        }
    }

    assert!(
        opened_links(&port.calls()).is_empty(),
        "a link below the confirmation opened"
    );
}

#[gpui::test]
fn a_click_through_the_scrim_on_a_link_opens_nothing(cx: &mut TestAppContext) {
    let (port, _launcher, cx) = link_view_asking(cx);
    click_second_link(cx);
    assert!(opened_links(&port.calls()).is_empty());
}

// =========================================================
// Tab through a view's content (C4)
// =========================================================

fn footer_primary(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher
            .view_footer(in_content, Some(window), cx)
            .primary
            .map(|hint| hint.label)
    })
}

#[gpui::test]
fn tab_reaches_a_views_links_in_reading_order_and_return_opens_the_focused_one(
    cx: &mut TestAppContext,
) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();

    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#0/fruit"),
        "the list comes first"
    );
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached the first link");
    tab(cx);
    press_and_release(cx, "enter");

    let calls = port.calls();
    assert_eq!(
        opened_links(&calls),
        [(1, NOTES.to_owned(), 1)],
        "the third Tab reached the second link"
    );
    assert!(activations(&calls).is_empty(), "Return ran the row too");
}

#[gpui::test]
fn the_footer_says_where_the_focused_link_goes(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_link_view(cx);
    assert_eq!(footer_primary(&launcher, cx).as_deref(), Some("Copy"));

    tab(cx);
    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com")
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Copy"),
        "focus left the link"
    );
}

/// The view of a gadget that has nothing to list: an empty state that
/// runs `actions`, which is the view's only stop.
fn lone_empty_state_view(actions: Actions<String>) -> Arc<ViewTree> {
    use torchsnap_ui_kit::components::{EmptyState, empty_state};

    checked(column(vec![empty_state(EmptyState {
        actions: Some(("retry".into(), actions)),
        ..EmptyState::new(Line::sanitized("Nothing here"))
    })]))
}

#[gpui::test]
fn the_footer_names_the_actions_of_a_views_lone_empty_state(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let actions = Actions::new()
        .primary("Retry", "retry".to_owned())
        .secondary("Report", "report".to_owned());
    port.deliver(
        1,
        update(1, 1, Some(lone_empty_state_view(actions)), None, None, 0),
    );
    settle(cx);

    assert_eq!(footer_primary(&launcher, cx).as_deref(), Some("Retry"));
}

#[gpui::test]
fn a_views_lone_empty_state_without_actions_names_none(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(lone_empty_state_view(Actions::new())),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    assert_eq!(footer_primary(&launcher, cx), None);
}

#[gpui::test]
fn a_focused_link_keeps_focus_when_the_next_tree_holds_it_again(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(1, update(1, 2, Some(link_view("5")), None, None, 0));
    settle(cx);

    assert!(in_content(&launcher, cx), "the link lost focus");
}

#[gpui::test]
fn a_focused_link_the_next_tree_drops_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(1, tree_update(1, 2, calc_tree(&["apple"], false), 0));
    settle(cx);

    assert!(field_focused(&launcher, cx));
}

#[test]
fn a_long_host_is_cut_from_the_front() {
    assert_eq!(super::super::elided_host("example.com"), "example.com");
    let long = format!("{}.example.com", "a".repeat(60));
    let elided = super::super::elided_host(&long);
    assert_eq!(elided.chars().count(), 40);
    assert!(elided.starts_with('…'));
    assert!(elided.ends_with(".example.com"));
}

#[gpui::test]
fn the_tab_walk_takes_a_views_links_in_the_order_the_view_shows_them_and_passes_an_actionables(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui_kit::primitives::{ActionableProps, MarkdownProps};

    const HEAD: &str = "[head](https://head.example.net/) above";
    const NOTE: &str = "[docs](https://docs.example.org/start) and more";
    let markdown = |source: &str| {
        Tree::from(MarkdownProps {
            source: Block::sanitized(source),
        })
    };
    // A link above a lone actionable whose child holds a link, and the
    // markdown of `LINKS` below it. The actionable's child is a leaf of the
    // stop walk, so its link is clicked, never tabbed to.
    let docs = Tree::from(ActionableProps {
        key: "docs".into(),
        label: Line::sanitized("Docs"),
        actions: Actions::new().primary("Copy", "copy".to_owned()),
        disabled: false,
        query_preview: None,
        child: keyed("note", markdown(NOTE)),
    });
    let tree = checked(column(vec![
        keyed("head", markdown(HEAD)),
        docs,
        keyed("notes", markdown(LINKS)),
    ]));
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    port.calls();

    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens head.example.net"),
        "the link above the actionable comes first"
    );
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/docs"),
        "then the actionable"
    );
    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com"),
        "then the view's markdown below it, past the link inside the actionable"
    );
}

// =========================================================
// Ctrl+D and Ctrl+U scroll a long detail from the field (C3)
// =========================================================

use torchsnap_ui_kit::components::{ListWithDetail, Share, list_with_detail, scroll_area};

/// A list keyed `notes` of 30 notes, each keyed and titled by its name,
/// beside `detail`.
fn notes_with_detail(detail: Tree) -> Arc<ViewTree> {
    checked(notes_beside(detail))
}

/// The tree of [`notes_with_detail`] before the host takes it.
fn notes_beside(detail: Tree) -> Tree {
    let notes: Vec<Tree> = (0..30)
        .map(|note| {
            let key = format!("note {note}");
            row(&key, &key, Actions::new())
        })
        .collect();
    list_with_detail(ListWithDetail {
        share: Share::TwoFifths,
        ..ListWithDetail::new(
            List::new("notes", Line::sanitized("notes"), notes),
            Some(detail),
        )
    })
}

/// The notes beside the detail of `note 0`, a scroll area keyed `detail`
/// of `lines` lines of text.
fn detail_of_lines(lines: usize) -> Arc<ViewTree> {
    notes_with_detail(
        scroll_area(
            "detail",
            (0..lines)
                .map(|line| text(&format!("line {line}")))
                .collect(),
        )
        .scrolled_by_search_field(),
    )
}

/// The launcher on the list with detail after its first tree, laid out.
fn on_list_with_detail(
    lines: usize,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(detail_of_lines(lines)), None, None, 0));
    settle(cx);
    (port, launcher, cx)
}

/// How far the detail that scrolls from the field is scrolled.
fn detail_scrolled(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        let path = open
            .keyboard
            .keyboard
            .scrolled_by_search_field()
            .expect("the detail scrolls from the field");
        open.keyboard
            .report
            .scroll_handle(path)
            .map_or(0.0, |handle| {
                torchsnap_ui::scroll::handle_steps::scrolled(&handle)
            })
    })
}

/// How high the pane of the detail that scrolls from the field is.
fn detail_viewport(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        let path = open
            .keyboard
            .keyboard
            .scrolled_by_search_field()
            .expect("the detail scrolls from the field");
        open.keyboard
            .report
            .scroll_handle(path)
            .map_or(0.0, |handle| f32::from(handle.bounds().size.height))
    })
}

fn has_scroll_hint(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .view_footer(false, None, cx)
            .hints
            .iter()
            .any(|hint| hint.label == "Scroll" && hint.also.is_some())
    })
}

#[gpui::test]
fn long_wrapped_code_in_the_detail_lets_the_detail_scroll_from_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let source: String = (0..80)
        .map(|line| format!("line {line} of the copied text\n"))
        .collect();
    let tree = notes_with_detail(
        scroll_area(
            "detail",
            vec![torchsnap_ui_kit::components::code(
                torchsnap_ui_kit::components::Code {
                    wrap: true,
                    ..torchsnap_ui_kit::components::Code::new(
                        "text",
                        torchsnap_ui_kit::text::Block::sanitized(&source),
                    )
                },
            )],
        )
        .scrolled_by_search_field(),
    );
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    settle(cx);
    assert!(
        has_scroll_hint(&launcher, cx),
        "the detail overflows, so Ctrl+D/U scroll it"
    );
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_an_overflowing_detail_from_the_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    assert!(field_focused(&launcher, cx));
    let text = field(&launcher, cx);

    press(cx, "ctrl-d");
    settle(cx);
    let down = detail_scrolled(&launcher, cx);
    assert_eq!(
        down,
        detail_viewport(&launcher, cx) / 2.0,
        "Ctrl+D scrolled the detail, which has no rows, by half its height"
    );

    press(cx, "ctrl-u");
    settle(cx);
    assert_eq!(
        detail_scrolled(&launcher, cx),
        0.0,
        "Ctrl+U scrolled it back"
    );
    assert_eq!(field(&launcher, cx), text, "Ctrl+U deleted in the field");
}

#[gpui::test]
fn ctrl_u_deletes_in_the_field_when_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(1, cx);
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query("=ab", window, cx)
    });
    cx.run_until_parked();

    press(cx, "ctrl-u");

    assert_eq!(field(&launcher, cx), "", "the field deleted to its start");
}

#[gpui::test]
fn the_footer_names_ctrl_d_and_ctrl_u_while_the_detail_overflows(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    assert!(has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn the_footer_leaves_ctrl_d_and_ctrl_u_out_while_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(1, cx);
    assert!(!has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn the_detail_pane_is_a_stop_of_tab(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/detail"),
        "the second Tab reached the detail, after the list"
    );
    assert!(in_content(&launcher, cx));
}

#[gpui::test]
fn the_arrows_and_page_keys_scroll_a_focused_detail_pane(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    tab(cx);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.current(None))
    });

    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    assert_eq!(
        detail_scrolled(&launcher, cx),
        torchsnap_ui::scroll::handle_steps::LINE_STEP
    );
    cx.simulate_keystrokes("pagedown");
    cx.run_until_parked();
    assert!(detail_scrolled(&launcher, cx) > 2.0 * torchsnap_ui::scroll::handle_steps::LINE_STEP);
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.current(None))
        }),
        selected,
        "the arrows scroll the pane and leave the list's selection"
    );
}

#[gpui::test]
fn tab_then_down_in_one_frame_scrolls_the_detail_and_leaves_the_list(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_list_with_detail(60, cx);
    tab(cx);
    let selected = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.current(None))
    });

    // No frame is drawn between the two keys.
    cx.simulate_keystrokes("tab down");

    assert_eq!(
        detail_scrolled(&launcher, cx),
        torchsnap_ui::scroll::handle_steps::LINE_STEP
    );
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.current(None))
        }),
        selected,
        "Down moved the list"
    );
}

// =========================================================
// A letter typed on a stop goes to the search field
// =========================================================

#[gpui::test]
fn a_letter_typed_while_a_stop_has_focus_goes_to_the_search_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(TOOLS));

    cx.simulate_keystrokes("x");

    assert!(
        field_focused(&launcher, cx),
        "the letter did not take focus back"
    );
    assert_eq!(field(&launcher, cx), "=x");
}

#[gpui::test]
fn a_letter_typed_while_a_link_has_focus_goes_to_the_search_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_link_view(cx);
    tab(cx);
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached a link");

    cx.simulate_keystrokes("x");

    assert!(field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=x");
}

#[gpui::test]
fn a_shortcut_or_a_space_typed_on_a_stop_stays_off_the_search_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);

    cx.simulate_keystrokes("ctrl-x space");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn a_letter_typed_on_the_buttons_of_a_views_overlay_stays_off_the_search_field(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    tab(cx);
    assert!(
        focused_stop(&launcher, cx).is_some(),
        "a dialog button has focus"
    );

    cx.simulate_keystrokes("x");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn a_letter_typed_on_a_control_of_the_card_other_than_a_stop_stays_there(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx), "a confirmation button has focus");

    cx.simulate_keystrokes("x");

    assert!(!field_focused(&launcher, cx));
    assert_eq!(field(&launcher, cx), "=");
}

// =========================================================
// Final review fixes
// =========================================================

#[gpui::test]
fn the_search_rows_escape_label_says_what_escape_does_with_a_confirmation_button_focused(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx));

    let label = launcher.update_in(cx, |launcher, window, cx| {
        launcher.search_row_escape(window, cx)
    });

    assert_eq!(label, "Cancel");
}

#[gpui::test]
fn tab_then_return_in_one_frame_runs_no_row(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    // Tab to the second link and Return, before any frame is drawn
    // between them.
    tab(cx);
    cx.simulate_keystrokes("tab enter");
    assert!(in_content(&launcher, cx));
    assert!(
        activations(&port.calls()).is_empty(),
        "Return ran the selected row"
    );
}

#[gpui::test]
fn ctrl_d_scrolls_a_long_detail_in_its_first_frame(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(detail_of_lines(60)), None, None, 0));
    cx.run_until_parked();

    press(cx, "ctrl-d");
    cx.update(|window, cx| window.simulate_next_frame(cx));

    assert!(detail_scrolled(&launcher, cx) > 0.0);
}

#[gpui::test]
fn a_views_scroll_area_is_a_stop_of_tab(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let lines = (0..80).map(|line| text(&format!("line {line}"))).collect();
    let scroll = Tree::from(DivProps {
        key: Some("log".into()),
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: OverflowMode::Auto,
        },
        children: lines,
        ..DivProps::default()
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![scroll]))), None, None, 0),
    );
    settle(cx);

    tab(cx);

    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/log"),
        "Tab did not reach the scroll area"
    );
    assert!(in_content(&launcher, cx));
}

// =========================================================
// The bars of a view in the launcher
// =========================================================

fn view_thumb(cx: &mut VisualTestContext) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(torchsnap_ui::scroll::scrollbar::THUMB_SELECTOR)
}

/// Delivers frames until the bars have seen the layout.
fn settle_bars(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        settle(cx);
    }
}

#[gpui::test]
fn a_list_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let fruit: Vec<String> = (0..60).map(|n| format!("f{n}")).collect();
    let fruit: Vec<&str> = fruit.iter().map(String::as_str).collect();
    port.deliver(1, tree_update(1, 1, calc_tree(&fruit, false), 0));
    settle_bars(cx);
    assert!(view_thumb(cx).is_none());
}

#[gpui::test]
fn a_grid_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    let port = calc();
    let (_, cx, _) = on_grid(&port, 400, cx);
    settle_bars(cx);
    assert!(view_thumb(cx).is_none());
}

/// Whether a launcher on `=` showing a `div` keyed `log` of 80 lines that
/// scrolls upright with `mode` has a bar at rest.
fn log_shows_a_bar(mode: torchsnap_ui_kit::tokens::OverflowMode, cx: &mut TestAppContext) -> bool {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    let lines = (0..80).map(|line| text(&format!("line {line}"))).collect();
    let mut scroll = DivProps {
        key: Some("log".into()),
        overflow: Overflow {
            x: OverflowMode::Hidden,
            y: mode,
        },
        children: lines,
        ..DivProps::default()
    };
    scroll.sizing.size.height = torchsnap_ui_kit::Size::Points(100.0);
    scroll.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    scroll.sizing.shrink = 0.0;
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![Tree::from(scroll)]))),
            None,
            None,
            0,
        ),
    );
    settle_bars(cx);
    let scrolls = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().is_some_and(|open| {
            open.keyboard
                .report
                .scroll_handle("view:1/#0/log")
                .is_some()
        })
    });
    assert!(scrolls, "the log scrolls");
    view_thumb(cx).is_some()
}

#[gpui::test]
fn a_scrolling_div_in_the_launcher_shows_no_bar_at_rest_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    assert!(!log_shows_a_bar(
        torchsnap_ui_kit::tokens::OverflowMode::Auto,
        cx
    ));
}

#[gpui::test]
fn a_div_of_overflow_scroll_in_the_launcher_keeps_its_bar(cx: &mut TestAppContext) {
    let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(false);
    assert!(log_shows_a_bar(
        torchsnap_ui_kit::tokens::OverflowMode::Scroll,
        cx
    ));
}

// =========================================================
// Stops, the focus and the pointer
// =========================================================

use torchsnap_ui_kit::components::{Button, button};
use torchsnap_ui_kit::primitives::{OverlayProps, TabgroupProps};

/// `child` in a `div` that takes the height its parent leaves, so a list
/// inside scrolls in it.
fn pane(child: Tree) -> Tree {
    let mut pane = DivProps {
        children: vec![child],
        ..DivProps::default()
    };
    pane.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    pane.sizing.grow = 1.0;
    pane.sizing.min.height = torchsnap_ui_kit::Size::Points(0.0);
    pane.sizing.min.width = torchsnap_ui_kit::Size::Points(0.0);
    pane.overflow = torchsnap_ui_kit::tokens::Overflow {
        x: torchsnap_ui_kit::tokens::OverflowMode::Hidden,
        y: torchsnap_ui_kit::tokens::OverflowMode::Hidden,
    };
    Tree::from(pane)
}

/// `child` in a pane keyed `key` that scrolls it upright.
fn scrolling_pane(key: &str, child: Tree) -> Tree {
    let Tree::Div(mut pane) = pane(child) else {
        unreachable!("a pane is a div");
    };
    pane.key = Some(key.into());
    pane.overflow.y = torchsnap_ui_kit::tokens::OverflowMode::Auto;
    Tree::Div(pane)
}

/// A button keyed and labelled `key` that runs `run <key>`.
fn tool(key: &str) -> Tree {
    button(Button::new(
        key,
        Line::sanitized(key),
        Actions::new().primary("Run", format!("run {key}")),
    ))
}

/// A tabgroup keyed `tools` of the buttons `a` and `b` side by side,
/// above a list keyed `rows` of `r0` to `r2`; every actionable runs
/// `run <key>`.
fn tools_view() -> Arc<ViewTree> {
    let tools = Tree::from(TabgroupProps {
        key: "tools".into(),
        active: false,
        initial: None,
        child: Tree::from(DivProps {
            children: vec![tool("a"), tool("b")],
            ..DivProps::default()
        }),
    });
    let rows = ["r0", "r1", "r2"]
        .iter()
        .map(|key| {
            row(
                key,
                key,
                Actions::new().primary("Run", format!("run {key}")),
            )
        })
        .collect();
    checked(column(vec![tools, pane(rows_list("rows", rows))]))
}

/// The renderer's path of the tabgroup of [`tools_view`].
const TOOLS: &str = "view:1/#0/tools";
/// The renderer's path of the list of [`tools_view`].
const ROWS: &str = "view:1/#0/#1/rows";

/// A launcher on `=` showing [`tools_view`], laid out and past any dwell.
fn on_tools<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tools_view()), None, None, 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

/// The key the stop at the renderer's `path` has selected.
fn selected_in(
    launcher: &Entity<Launcher>,
    path: &str,
    cx: &mut VisualTestContext,
) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        let keyboard = &launcher.view.as_ref()?.keyboard.keyboard;
        keyboard.current(keyboard.stop_at(path)?)?.key
    })
}

#[gpui::test]
fn tab_goes_from_the_field_to_a_tabgroup_then_a_list_and_escape_comes_back(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    assert!(field_focused(&launcher, cx));

    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(TOOLS));
    assert!(in_content(&launcher, cx));
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some(ROWS),
        "a list is one stop after the group"
    );

    escape(cx);
    assert!(
        field_focused(&launcher, cx),
        "Escape took focus to the field"
    );
    assert_eq!(field(&launcher, cx), "=", "and left the query");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

#[gpui::test]
fn the_arrows_move_the_focused_stops_selection_and_leave_the_active_stops(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    tab(cx);
    tab(cx);

    press(cx, "down down");

    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("a"),
        "the tabgroup takes the field's keys and stayed"
    );

    // From the field the arrows go to the active stop, the group.
    escape(cx);
    press(cx, "right");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("b"));
    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
}

#[gpui::test]
fn return_on_a_focused_stop_runs_its_selected_actionable(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_tools(&port, cx);
    tab(cx);
    tab(cx);
    press(cx, "down enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/rows/r1".to_owned(), Slot::Primary)],
        "the focused list's row ran"
    );

    escape(cx);
    press(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/tools/#0/a".to_owned(), Slot::Primary)],
        "from the field, the active stop's member"
    );
}

#[gpui::test]
fn a_click_on_a_row_selects_it_and_runs_its_primary(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    let r2 = cx.debug_bounds("r2").expect("the row is drawn");

    cx.simulate_click(r2.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/rows/r2".to_owned(), Slot::Primary)]
    );
    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
}

#[gpui::test]
fn the_pointer_selects_the_group_member_it_moves_over(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("a"));
    let b = cx.debug_bounds("b").expect("the button is drawn");

    cx.simulate_mouse_move(b.center(), None, gpui::Modifiers::none());
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx).as_deref(), Some("b"));
    assert!(
        activations(&port.calls()).is_empty(),
        "pointing runs nothing"
    );
}

#[gpui::test]
fn a_select_selects_in_the_first_stop_that_holds_the_key_and_leaves_the_active_stop(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_tools(&port, cx);
    let active = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.keyboard.active())
    });

    let stamp = stamp_of(&launcher, 0, cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            None,
            vec![Effect::Select("r2".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected_in(&launcher, ROWS, cx).as_deref(), Some("r2"));
    assert_eq!(selected(&launcher, cx).as_deref(), Some("a"));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.keyboard.active())
        }),
        active,
        "the active stop stays the group"
    );
}

/// Two lists side by side, keyed `left` and `right`, of 1 000 letters
/// each, of which the tree holds the first 50.
fn two_long_lists() -> Arc<ViewTree> {
    let letters = |key: &str| {
        let rows = (0..50)
            .map(|n| {
                let row_key = format!("{key}{n}");
                row(&row_key, &row_key, Actions::new())
            })
            .collect();
        let mut letters = rows_list(key, rows);
        if let Primitive::VirtualList(props) = &mut letters {
            props.total = 1_000;
        }
        pane(letters)
    };
    let mut side_by_side = DivProps {
        children: vec![letters("left"), letters("right")],
        ..DivProps::default()
    };
    side_by_side.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    side_by_side.sizing.grow = 1.0;
    side_by_side.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    checked(Tree::from(side_by_side))
}

/// Presses Down until the list at the renderer's `path` selects row
/// `index`, drawing each frame, so the list scrolls along.
fn arrow_down_in(path: &str, index: u32, launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    let row = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.keyboard.keyboard.selected_rows().get(path).copied())
        })
    };
    while row(launcher, cx).is_some_and(|at| at < index) {
        press(cx, "down");
        settle(cx);
    }
    assert_eq!(row(launcher, cx), Some(index));
}

#[gpui::test]
fn each_long_list_asks_for_its_own_excerpt_by_its_key_path(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(two_long_lists()), None, None, 0));
    settle(cx);
    assert!(excerpts_asked(&port).is_empty(), "both tops are held");

    arrow_down_in("view:1/#0/#0/left", 49, &launcher, cx);
    let key_paths: Vec<String> = excerpts_asked(&port)
        .into_iter()
        .map(|excerpt| excerpt.key_path)
        .collect();
    assert_eq!(key_paths, ["left"], "only the list that moved asks");

    tab(cx);
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/right")
    );
    arrow_down_in("view:1/#0/#1/right", 49, &launcher, cx);
    let key_paths: Vec<String> = excerpts_asked(&port)
        .into_iter()
        .map(|excerpt| excerpt.key_path)
        .collect();
    assert_eq!(key_paths, ["right"]);
}

/// The footer names what Escape does under a view's overlay: it closes
/// the overlay, with or without a dismiss command of the gadget.
#[gpui::test]
fn the_escape_hint_under_a_views_overlay_says_cancel(cx: &mut TestAppContext) {
    for dismiss in [Some("close".to_owned()), None] {
        let overlay = Tree::from(OverlayProps {
            label: Line::sanitized("Rename"),
            dismiss,
            child: tool("ok"),
        });
        let port = calc();
        let (launcher, cx) = launcher(&port, cx);
        type_query(&launcher, "=", cx);
        port.deliver(
            1,
            update(
                1,
                1,
                Some(checked(column(vec![text("Notes"), overlay]))),
                None,
                None,
                0,
            ),
        );
        settle(cx);
        let hint = launcher.update_in(cx, |launcher, window, cx| {
            let in_content = launcher.content_focused(window, cx);
            launcher.escape_hint(in_content, None, cx)
        });
        assert_eq!(hint, "Cancel");
    }
}

#[gpui::test]
fn escape_on_an_overlay_asks_the_host_to_dismiss_it(cx: &mut TestAppContext) {
    let overlay = Tree::from(OverlayProps {
        label: Line::sanitized("Rename"),
        dismiss: Some("close".to_owned()),
        child: tool("ok"),
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![text("Notes"), overlay]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    port.calls();

    escape(cx);

    let calls = port.calls();
    assert_eq!(
        calls,
        [ViewCall::Dismiss {
            session: session(1),
            version: 1,
            path: "/#0/#1".into(),
        }]
    );
    assert_eq!(field(&launcher, cx), "=", "Escape left the field alone");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_some()));
}

/// A gadget's kit dialog that asks before a note is deleted: Delete sends
/// `delete`, and with `cancel` a button labelled so sends `keep`.
fn delete_note_dialog(cancel: Option<&str>) -> Tree {
    use torchsnap_ui_kit::components::{Dialog, DialogAction, dialog};
    dialog(Dialog {
        key: "delete-note".into(),
        tone: torchsnap_ui_kit::tokens::Scale::Danger,
        icon: None,
        title: Line::sanitized("Delete this note?"),
        message: None,
        confirm: DialogAction {
            label: Line::sanitized("Delete"),
            message: "delete".to_owned(),
        },
        cancel: cancel.map(|label| DialogAction {
            label: Line::sanitized(label),
            message: "keep".to_owned(),
        }),
    })
}

/// The footer and the search row name the button Escape answers as under
/// a gadget's kit dialog, the confirm button when it has no cancel.
#[gpui::test]
fn the_escape_hint_under_a_kit_dialog_names_the_button_escape_runs(cx: &mut TestAppContext) {
    for (cancel, expected) in [(Some("Keep Note"), "Keep Note"), (None, "Delete")] {
        let port = calc();
        let (launcher, cx) = launcher(&port, cx);
        type_query(&launcher, "=", cx);
        let tree = checked(column(vec![text("Notes"), delete_note_dialog(cancel)]));
        port.deliver(1, update(1, 1, Some(tree), None, None, 0));
        settle(cx);
        let (footer, search_row) = launcher.update_in(cx, |launcher, window, cx| {
            let in_content = launcher.content_focused(window, cx);
            (
                launcher.escape_hint(in_content, None, cx),
                launcher.search_row_escape(window, cx),
            )
        });
        assert_eq!(footer, expected);
        assert_eq!(search_row, expected);
    }
}

#[gpui::test]
fn return_under_a_gadgets_kit_dialog_runs_its_confirm_button(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let tree = checked(column(vec![
        text("Notes"),
        delete_note_dialog(Some("Cancel")),
    ]));
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    port.calls();

    press(cx, "enter");

    let ran = activations(&port.calls());
    assert_eq!(ran.len(), 1, "one button ran: {ran:?}");
    assert!(ran[0].1.ends_with("/confirm"), "Return ran {:?}", ran[0].1);
    assert_eq!(ran[0].2, Slot::Primary);
}

// =========================================================
// Held keys
// =========================================================

/// `key` staying down after its press: the platform repeats it `count`
/// times with `is_held` set, then it comes up.
fn repeat_and_release(cx: &mut VisualTestContext, key: &str, count: usize) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    for _ in 0..count {
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: keystroke.clone(),
            is_held: true,
            prefer_character_input: false,
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

/// A launcher on `=` showing the gadget's kit dialog that asks before a
/// note is deleted, its confirm button selected.
fn on_kit_dialog<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    let tree = checked(column(vec![
        text("Notes"),
        delete_note_dialog(Some("Cancel")),
    ]));
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    port.calls();
    (launcher, cx)
}

/// The Return that opened the dialog is still down: its repeats reach the
/// dialog, whose confirm button is selected, and press nothing. The next
/// press does.
#[gpui::test]
fn a_held_return_under_a_gadgets_kit_dialog_presses_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_kit_dialog(&port, cx);

    repeat_and_release(cx, "enter", 3);
    assert!(
        activations(&port.calls()).is_empty(),
        "a repeat pressed the dialog's button"
    );

    press_and_release(cx, "enter");
    let ran = activations(&port.calls());
    assert_eq!(ran.len(), 1, "a fresh press runs one button: {ran:?}");
    assert!(ran[0].1.ends_with("/confirm"), "Return ran {:?}", ran[0].1);
}

#[gpui::test]
fn a_held_space_under_a_gadgets_kit_dialog_presses_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_kit_dialog(&port, cx);

    repeat_and_release(cx, "space", 3);

    assert!(activations(&port.calls()).is_empty());
    assert_eq!(field(&launcher, cx), "=");
}

/// The focus is on the search field, not on the overlay: Return still
/// reaches the dialog's selected button, and a repeat still presses
/// nothing.
#[gpui::test]
fn a_held_return_under_a_kit_dialog_with_focus_on_the_field_presses_nothing(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_kit_dialog(&port, cx);
    launcher.update_in(cx, |launcher, window, cx| {
        window.focus(&launcher.input.focus_handle(cx), cx);
    });
    settle(cx);
    assert!(field_focused(&launcher, cx));

    for key in ["enter", "space"] {
        repeat_and_release(cx, key, 3);
        assert!(
            activations(&port.calls()).is_empty(),
            "a repeat of {key} pressed the dialog's button"
        );
    }
    assert_eq!(field(&launcher, cx), "=", "a repeat typed into the field");

    press_and_release(cx, "enter");
    let ran = activations(&port.calls());
    assert_eq!(ran.len(), 1, "a fresh press runs one button: {ran:?}");
    assert!(ran[0].1.ends_with("/confirm"), "Return ran {:?}", ran[0].1);
}

/// Tab put the focus on the dialog's buttons: a repeat presses nothing
/// there either.
#[gpui::test]
fn a_held_return_or_space_on_a_kit_dialogs_buttons_presses_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_kit_dialog(&port, cx);
    tab(cx);
    assert!(
        focused_stop(&launcher, cx).is_some(),
        "Tab reached the dialog's buttons"
    );

    for key in ["enter", "space"] {
        repeat_and_release(cx, key, 3);
        assert!(
            activations(&port.calls()).is_empty(),
            "a repeat of {key} pressed the dialog's button"
        );
    }

    press_and_release(cx, "enter");
    let ran = activations(&port.calls());
    assert_eq!(ran.len(), 1, "a fresh press runs one button: {ran:?}");
    assert!(ran[0].1.ends_with("/confirm"), "Return ran {:?}", ran[0].1);
}

/// The press runs the selected row's action once; its repeats run nothing.
#[gpui::test]
fn a_held_return_runs_the_selected_actionable_once(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_trash(&port, cx);

    press(cx, "enter");
    repeat_and_release(cx, "enter", 3);

    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Primary)]
    );

    press_and_release(cx, "enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Primary)],
        "the next press runs it again"
    );
}

/// With confirmations off, a held Cmd+Backspace deleted book after book.
#[gpui::test]
fn with_confirmations_off_a_held_cmd_backspace_deletes_one_book(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    set_confirm_destructive(&launcher, false, cx);

    press(cx, "cmd-backspace");
    repeat_and_release(cx, "cmd-backspace", 3);

    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)]
    );
    assert!(!waiting(&launcher, cx));

    press_and_release(cx, "cmd-backspace");
    assert_eq!(
        activations(&port.calls()),
        [(1, book_row("dune"), Slot::Delete)],
        "the next press deletes again"
    );
}

/// A held letter is no slot key and no Return or Space: it still reaches
/// the platform's text input, under an overlay too.
#[gpui::test]
fn a_held_letter_under_a_gadgets_kit_dialog_still_goes_on_to_the_text_input(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_kit_dialog(&port, cx);
    launcher.update_in(cx, |launcher, window, cx| {
        window.focus(&launcher.input.focus_handle(cx), cx);
    });
    settle(cx);

    let typed = cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse("a").expect("a valid key"),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        )
    });

    assert!(typed.propagate, "the repeat stopped before the text input");
}

#[gpui::test]
fn a_views_overlay_darkens_the_whole_card(cx: &mut TestAppContext) {
    let overlay = Tree::from(OverlayProps {
        label: Line::sanitized("Rename"),
        dismiss: Some("close".to_owned()),
        child: tool("ok"),
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![text("Notes"), overlay]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    let scrim = cx
        .debug_bounds(torchsnap_ui::primitive::OVERLAY_SCRIM_SELECTOR)
        .expect("the overlay is drawn");
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    let view = cx.debug_bounds("view-area").expect("the view is drawn");
    assert!(
        card.origin.y < view.origin.y && view.bottom() < card.bottom(),
        "the card holds the search row above the view and the footer below"
    );
    assert_eq!(scrim, card);
}

// =========================================================
// The stack, closed windows, pages and kept scroll offsets
// =========================================================

#[gpui::test]
fn messages_to_a_view_in_a_closed_window_apply_nowhere(cx: &mut TestAppContext) {
    use crate::shell::registry;
    use crate::shell::spec::WindowId;

    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);
    cx.update(|cx| registry::force_close(WindowId::Launcher, cx));
    cx.run_until_parked();

    port.deliver(1, tree_update(1, 1, calc_tree(&["apple"], false), 0));
    cx.run_until_parked();

    let shown = cx.read_entity(&launcher, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.shown_tree().is_some())
    });
    assert!(!shown, "the tree reached no view");
}

#[gpui::test]
fn a_view_whose_prefix_routes_to_another_view_stacks_instead_of_taking_the_prefix(
    cx: &mut TestAppContext,
) {
    // `entry` declares `=`, but `=` leads to `calc`: typing the prefix
    // would not open `entry`, so an open-view of it must not type it.
    let port = Arc::new(ViewPort {
        routes: vec![("=".into(), "calculator".into(), "calc".into())],
        entries: rows(&["alpha"]),
        declared: vec![("calculator".into(), "entry".into(), "=".into())],
        ..ViewPort::default()
    });
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "a", cx);
    port.calls();

    open_from(&launcher, request("entry", "7"), OpenOrigin::Results, cx);

    assert_eq!(
        opened_query(&port.calls()),
        [("entry".to_owned(), "7".to_owned())]
    );
    assert_eq!(field(&launcher, cx), "7", "no prefix in the field");
    assert!(launcher.read_with(cx, |launcher, _| {
        matches!(
            launcher.view.as_ref().map(|open| &open.activation),
            Some(Activation::Action)
        )
    }));
}

#[gpui::test]
fn page_up_moves_the_selection_back_by_the_rows_in_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, cx);
    arrow_down_to(30, &launcher, cx);
    let page = visible(&launcher, "view:1/letters", cx).len() as u32;
    assert!(page > 1, "the view shows a few rows: {page}");

    press(cx, "pageup");

    assert_eq!(selected_index(&launcher, cx), Some(30 - page));
}

/// Wrapped code is as tall as its lines, so the `div` that scrolls it is
/// the stop; unwrapped code is a list of its lines and a stop itself.
#[gpui::test]
fn a_views_code_is_a_stop_of_tab(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::{Code, code};

    let lines = (0..200)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![
                scrolling_pane(
                    "log",
                    code(Code {
                        wrap: true,
                        ..Code::new("wrapped", Block::sanitized(&lines))
                    }),
                ),
                pane(code(Code::new("lines", Block::sanitized(&lines)))),
            ]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/log"),
        "the `div` around wrapped code scrolls it"
    );
    tab(cx);
    assert_eq!(
        focused_stop(&launcher, cx).as_deref(),
        Some("view:1/#0/#1/lines"),
        "unwrapped code is a list of its lines"
    );
}

#[gpui::test]
fn the_detail_of_another_item_starts_at_its_top(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_list_with_detail(60, cx);
    press(cx, "ctrl-d");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "Ctrl+D scrolled the detail"
    );

    // The gadget keys each item's detail by the item.
    let tree = notes_with_detail(
        scroll_area(
            "note 1",
            (0..60).map(|line| text(&format!("b {line}"))).collect(),
        )
        .scrolled_by_search_field(),
    );
    port.deliver(1, update(1, 2, Some(tree), None, None, 0));
    settle(cx);

    assert_eq!(detail_scrolled(&launcher, cx), 0.0);
}

#[gpui::test]
fn another_session_of_the_same_view_starts_at_the_top_of_its_detail(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_list_with_detail(60, cx);
    press(cx, "ctrl-d");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "Ctrl+D scrolled the detail"
    );

    // The view closes and opens again as a session of its own.
    type_query(&launcher, "", cx);
    type_query(&launcher, "=", cx);
    port.deliver(2, update(2, 1, Some(detail_of_lines(60)), None, None, 0));
    settle(cx);

    assert_eq!(
        detail_scrolled(&launcher, cx),
        0.0,
        "the new session starts at the top"
    );
}

#[gpui::test]
fn a_scroll_node_keeps_its_offset_when_a_sibling_without_a_key_appears(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::tokens::{Overflow, OverflowMode};

    // A log keyed `log` that scrolls from the field, under `before` lines
    // of text without a key.
    let view = |before: usize| {
        let mut log = DivProps {
            key: Some("log".into()),
            overflow: Overflow {
                x: OverflowMode::Hidden,
                y: OverflowMode::Auto,
            },
            scrolled_by_search_field: true,
            children: (0..80).map(|line| text(&format!("line {line}"))).collect(),
            ..DivProps::default()
        };
        log.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
        log.sizing.grow = 1.0;
        log.sizing.min.height = torchsnap_ui_kit::Size::Points(0.0);
        let mut children: Vec<Tree> = (0..before).map(|_| text("Today")).collect();
        children.push(Tree::from(log));
        checked(column(children))
    };
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(view(0)), None, None, 0));
    settle(cx);
    press(cx, "ctrl-d");
    settle(cx);
    let scrolled = detail_scrolled(&launcher, cx);
    assert!(scrolled > 0.0, "Ctrl+D scrolled the log");

    port.deliver(1, update(1, 2, Some(view(1)), None, None, 0));
    settle(cx);

    assert_eq!(detail_scrolled(&launcher, cx), scrolled);
}

#[gpui::test]
fn a_link_inside_an_actionable_opens_through_the_host_and_a_click_beside_it_runs_the_actionable(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui_kit::primitives::{ActionableProps, MarkdownProps};

    const NOTE: &str = "[docs](https://example.com/docs) and more";
    let docs = Tree::from(ActionableProps {
        key: "docs".into(),
        label: Line::sanitized("Docs"),
        actions: Actions::new().primary("Copy", "copy".to_owned()),
        disabled: false,
        query_preview: None,
        child: keyed(
            "note",
            Tree::from(MarkdownProps {
                source: Block::sanitized(NOTE),
            }),
        ),
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![docs]))), None, None, 0),
    );
    settle(cx);
    port.calls();

    // The paragraph starts with the note's one link.
    click_second_link(cx);
    let calls = port.calls();
    assert_eq!(
        opened_links(&calls),
        [(1, "/#0/docs/note/#0".to_owned(), 0)]
    );
    assert!(activations(&calls).is_empty(), "the link runs nothing else");

    let actionable = cx.debug_bounds("docs").expect("the actionable is drawn");
    cx.simulate_click(
        gpui::point(
            actionable.origin.x + actionable.size.width - gpui::px(4.),
            actionable.center().y,
        ),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(
        activations(&calls),
        [(1, "/#0/docs".to_owned(), Slot::Primary)]
    );
    assert!(opened_links(&calls).is_empty(), "the click opens no link");
}

// =========================================================
// UI tree paths
// =========================================================

#[test]
fn node_at_finds_a_node_by_its_ui_tree_path_and_a_row_by_its_place() {
    let row = |key: &str| list_entry::<String>(ListEntry::new(key, Line::sanitized(key)));
    let mut rows = list(List::new(
        "rows",
        Line::sanitized("Rows"),
        vec![row("a"), row("b")],
    ));
    if let Primitive::VirtualList(props) = &mut rows {
        props.offset = 40;
        props.total = 100;
    }
    let tree = Primitive::from(DivProps {
        children: vec![rows],
        ..DivProps::default()
    });
    assert_eq!(node_at(&tree, "/#0"), Some(&tree));
    assert_eq!(node_at(&tree, "/#0/rows/b"), Some(&row("b")));
    assert_eq!(node_at(&tree, "/#0/rows/c"), None);
    assert_eq!(node_at(&tree, "/#1"), None);
}

// =========================================================
// The view's height: its content's, at most the area (ADR 49)
// =========================================================

/// The greatest height of the view's area: a full page of result rows.
const FULL_AREA: f32 =
    super::super::results::PAGE_SIZE as f32 * crate::shared::launcher_parts::ResultRow::HEIGHT;

/// `children` in a column whose root asks for the whole area.
fn whole_area(children: Vec<Tree>) -> Tree {
    let Tree::Div(mut root) = column(children) else {
        unreachable!("a column is a div");
    };
    root.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    Tree::Div(root)
}

fn area_height(cx: &mut VisualTestContext) -> f32 {
    f32::from(
        cx.debug_bounds("view-area")
            .expect("the view is drawn")
            .size
            .height,
    )
}

#[gpui::test]
fn a_view_is_as_tall_as_its_content_and_the_card_follows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(tree(&["milk", "eggs"])), None, None, 0),
    );
    settle(cx);

    assert_eq!(
        area_height(cx),
        2.0 * torchsnap_ui_kit::components::EntrySize::Single.height()
    );
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    let area = cx.debug_bounds("view-area").expect("the view is drawn");
    assert_eq!(
        card.bottom() - area.bottom(),
        gpui::px(crate::shared::launcher_parts::LauncherFooter::HEIGHT),
        "the card ends with the footer under the two rows"
    );
}

#[gpui::test]
fn a_view_taller_than_the_area_stops_at_it_and_its_list_scrolls(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let notes: Vec<String> = (0..60).map(|n| format!("n{n}")).collect();
    let notes: Vec<&str> = notes.iter().map(String::as_str).collect();
    port.deliver(1, update(1, 1, Some(tree(&notes)), None, None, 0));
    settle(cx);

    assert_eq!(area_height(cx), FULL_AREA);
    let (viewport, scrolls_by) = launcher.read_with(cx, |launcher, _| {
        let handle = launcher
            .view
            .as_ref()
            .and_then(|open| open.keyboard.report.scroll_handle("view:1/notes"))
            .expect("the list scrolls");
        (
            f32::from(handle.bounds().size.height),
            f32::from(handle.max_offset().y),
        )
    });
    assert_eq!(viewport, FULL_AREA, "the list ends with the area");
    assert!(scrolls_by > 0.0, "the rows past the area scroll into it");
}

#[gpui::test]
fn a_view_whose_root_asks_for_all_of_the_height_gets_the_whole_area(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let notes = whole_area(vec![text("Notes")]);
    port.deliver(1, update(1, 1, Some(checked(notes)), None, None, 0));
    settle(cx);

    assert_eq!(area_height(cx), FULL_AREA);
}

// =========================================================
// Placeholders before the first tree, pictures, code (round 63)
// =========================================================

#[gpui::test]
fn placeholder_rows_stand_in_for_the_first_tree_until_it_arrives(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::PLACEHOLDER_ROWS_KEY;

    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    cx.executor()
        .advance_clock(torchsnap_ui::loading::LOADING_DELAY);
    settle(cx);
    assert!(
        cx.debug_bounds(PLACEHOLDER_ROWS_KEY).is_some(),
        "the view waits for its first tree"
    );
    assert_eq!(
        area_height(cx),
        torchsnap_ui_kit::components::EntrySize::Single.height(),
        "under one row, so the view grows from a small card"
    );

    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    settle(cx);
    assert!(cx.debug_bounds(PLACEHOLDER_ROWS_KEY).is_none());
}

#[gpui::test]
fn a_refused_first_tree_leaves_no_placeholder_rows(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::components::PLACEHOLDER_ROWS_KEY;

    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, None, Some("too deep"), None, 0));
    settle(cx);
    assert!(
        cx.debug_bounds(PLACEHOLDER_ROWS_KEY).is_none(),
        "no tree is on its way"
    );
}

#[gpui::test]
fn a_picture_the_session_holds_no_bytes_for_keeps_the_still_placeholder(cx: &mut TestAppContext) {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key("never-sent".into()),
        alt: Alt::Text(Line::sanitized("A cat")),
        fit: Default::default(),
    });
    let frame = Tree::from(DivProps {
        key: Some("photo".into()),
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    });
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![frame]))), None, None, 0),
    );
    settle(cx);

    // No wait passed: a picture that does not come shows its placeholder
    // at once, and it does not pulse.
    let tint = cx.update(|_, cx| {
        torchsnap_ui::theme::palette(cx)
            .placeholder
            .opacity(torchsnap_ui::loading::SKELETON_OPACITY)
    });
    let frame = cx.debug_bounds("photo").expect("laid out");
    let painted: Vec<_> = cx.update(|window, _| {
        let scale = window.scale_factor();
        torchsnap_ui::test_support::quads::painted_quads(window)
            .iter()
            .filter(|quad| quad.background.as_solid() == Some(tint))
            .map(|quad| quad.bounds.size.width.0 / scale)
            .collect()
    });
    assert_eq!(painted, [f32::from(frame.size.width)]);
}

/// Unwrapped code of `lines` lines keyed `code`.
fn unwrapped_code(lines: usize) -> Tree {
    let source: String = (0..lines)
        .map(|line| format!("let line_{line} = {line};"))
        .collect::<Vec<_>>()
        .join("\n");
    torchsnap_ui_kit::components::code(torchsnap_ui_kit::components::Code::new(
        "code",
        torchsnap_ui_kit::text::Block::sanitized(&source),
    ))
}

/// The launcher on `=` with `tree` as its first tree, laid out.
fn on_tree(
    tree: Tree,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(checked(tree)), None, None, 0));
    settle(cx);
    settle(cx);
    (port, launcher, cx)
}

#[gpui::test]
fn unwrapped_code_alone_takes_none_of_the_fields_keys(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(80)]), cx);
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        assert_eq!(open.keyboard.keyboard.active(), None);
        assert!(open.keyboard.current(None).is_none(), "nothing is selected");
    });
}

#[gpui::test]
fn unwrapped_code_above_a_list_leaves_the_fields_arrows_to_the_list(cx: &mut TestAppContext) {
    let notes = rows_list(
        "notes",
        ["milk", "eggs"]
            .iter()
            .map(|note| row(note, note, Actions::new()))
            .collect(),
    );
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(3), notes]), cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("milk"));
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("eggs"));
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_unwrapped_code_from_the_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![unwrapped_code(80)]), cx);
    assert!(
        has_scroll_hint(&launcher, cx),
        "the code is taller than the view"
    );

    press(cx, "ctrl-d");
    settle(cx);
    let down = detail_scrolled(&launcher, cx);
    assert!(down > 0.0, "Ctrl+D scrolled the code");
    press(cx, "ctrl-u");
    settle(cx);
    assert!(
        detail_scrolled(&launcher, cx) < down,
        "Ctrl+U scrolled it back"
    );
}

/// Unwrapped code of `lines` lines in a pane `height` points high.
fn code_in_pane(lines: usize, height: f32) -> Tree {
    pane_of(unwrapped_code(lines), height)
}

/// Unwrapped code of `lines` lines of 400 characters, wider than the
/// launcher, in a pane `height` points high.
fn wide_code_in_pane(lines: usize, height: f32) -> Tree {
    let source = vec!["x".repeat(400); lines].join("\n");
    let code = torchsnap_ui_kit::components::code(torchsnap_ui_kit::components::Code::new(
        "code",
        torchsnap_ui_kit::text::Block::sanitized(&source),
    ));
    pane_of(code, height)
}

fn pane_of(code: Tree, height: f32) -> Tree {
    let mut pane = DivProps {
        key: Some("pane".into()),
        children: vec![code],
        ..DivProps::default()
    };
    pane.layout.axis = torchsnap_ui_kit::tokens::Axis::Vertical;
    pane.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    pane.sizing.size.height = torchsnap_ui_kit::Size::Points(height);
    pane.sizing.shrink = 0.0;
    Tree::from(pane)
}

/// Draws frames until the detail's pane keeps its height for two rounds
/// of them, and returns that height. A bar's strip is decided from the
/// last layout, so the pane has its final height a few frames after the
/// tree arrived, and how many frames that takes is not what a test is
/// about.
fn settled_detail_viewport(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    let mut last = detail_viewport(launcher, cx);
    for _ in 0..10 {
        settle(cx);
        let now = detail_viewport(launcher, cx);
        if now == last {
            return now;
        }
        last = now;
    }
    panic!("the pane's height keeps changing, now {last}");
}

/// Presses `keys` one by one and returns how far the detail is scrolled
/// after each.
fn scrolled_after(
    keys: &[&'static str],
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> Vec<(&'static str, f32)> {
    let mut moves = Vec::new();
    for &key in keys {
        press(cx, key);
        settle(cx);
        settle(cx);
        moves.push((key, detail_scrolled(launcher, cx)));
    }
    moves
}

/// Ctrl+D and Ctrl+U move a list of lines to read by half its height in
/// points, not by rows: a pane of 110 points moves by 55, which is no
/// multiple of the 20 point lines.
#[gpui::test]
fn ctrl_d_and_ctrl_u_move_unwrapped_code_by_half_its_height(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![code_in_pane(80, 110.0)]), cx);
    assert_eq!(settled_detail_viewport(&launcher, cx), 110.0);

    let moves = scrolled_after(&["ctrl-d", "ctrl-d", "ctrl-u", "ctrl-u"], &launcher, cx);
    assert_eq!(
        moves,
        [
            ("ctrl-d", 55.0),
            ("ctrl-d", 110.0),
            ("ctrl-u", 55.0),
            ("ctrl-u", 0.0),
        ],
    );
}

/// A view in the launcher shows its bars on hover only, so code wider than
/// the pane gets no strip for a horizontal bar, whatever the system shows,
/// and the step is half the pane.
#[gpui::test]
fn ctrl_d_and_ctrl_u_move_unwrapped_code_by_half_the_pane_whatever_the_system_shows(
    cx: &mut TestAppContext,
) {
    for hides in [false, true] {
        let _system = torchsnap_ui::test_support::scrollbars::SystemScrollbars::hiding(hides);
        let (_port, launcher, cx) = on_tree(column(vec![wide_code_in_pane(80, 110.0)]), cx);
        assert_eq!(
            settled_detail_viewport(&launcher, cx),
            110.0,
            "system hiding {hides}"
        );

        let moves = scrolled_after(&["ctrl-d", "ctrl-d", "ctrl-u", "ctrl-u"], &launcher, cx);
        assert_eq!(
            moves,
            [
                ("ctrl-d", 55.0),
                ("ctrl-d", 110.0),
                ("ctrl-u", 55.0),
                ("ctrl-u", 0.0),
            ],
            "system hiding {hides}"
        );
    }
}

/// A pane lower than a line still moves, by half its height.
#[gpui::test]
fn ctrl_d_moves_unwrapped_code_in_a_low_pane_by_half_its_height(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_tree(column(vec![code_in_pane(80, 30.0)]), cx);
    assert_eq!(settled_detail_viewport(&launcher, cx), 30.0);

    let moves = scrolled_after(&["ctrl-d"], &launcher, cx);
    assert_eq!(moves, [("ctrl-d", 15.0)]);
}

// =========================================================
// The selection that counts
// =========================================================

use super::super::actions::DETAIL_OVERFLOW;

/// Whether a key context on the focus path, as the last frame left them,
/// holds `key`. The bindings and the launcher's slot keys go by them.
fn context_has(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains(key))
    })
}

/// A row keyed `key` that opens itself and, with `delete`, deletes itself.
fn opening_row(key: &str, delete: bool) -> Tree {
    let actions = Actions::new().primary("Open", format!("open {key}"));
    let actions = if delete {
        actions.delete(format!("delete {key}"))
    } else {
        actions
    };
    row(key, key, actions)
}

/// Two lists side by side: `left` of `l0` to `l4`, which only open, and
/// `right` of `r0` to `r4`, which also delete. The left one is active.
/// They take the whole area, so each has room under its rows.
fn two_lists() -> Arc<ViewTree> {
    let list_of = |key: &str, prefix: &str, delete: bool| {
        let rows = (0..5)
            .map(|n| opening_row(&format!("{prefix}{n}"), delete))
            .collect();
        pane(rows_list(key, rows))
    };
    let mut side_by_side = DivProps {
        children: vec![list_of("left", "l", false), list_of("right", "r", true)],
        ..DivProps::default()
    };
    side_by_side.layout.align = torchsnap_ui_kit::tokens::Align::Stretch;
    side_by_side.sizing.grow = 1.0;
    side_by_side.sizing.min.height = torchsnap_ui_kit::Size::Fraction(1.0);
    checked(Tree::from(side_by_side))
}

/// The renderer's path of the right list of [`two_lists`].
const RIGHT: &str = "view:1/#0/#1/right";

/// A launcher on `=` showing [`two_lists`], laid out and past any dwell,
/// with the selection told to a view that asks for it.
fn on_two_lists<'a>(
    port: &Arc<ViewPort>,
    subscribes: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, (two_lists(), subscribes), 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    port.state().stamps.clear();
    (launcher, cx)
}

#[gpui::test]
fn the_view_hears_the_selection_of_the_second_list_tab_put_the_focus_on(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    tab(cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let told = selections(&port);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        told[0].0.as_deref(),
        Some("r0"),
        "the focus move put the selection that counts on the right list"
    );
    assert!(
        told[0].1.is_some(),
        "Tab is the user's move, so it is stamped"
    );

    press(cx, "down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0.as_deref(), Some("r1"));
}

/// A point in the right list of [`two_lists`] below its last row, where no
/// entry is.
fn below_the_right_lists_rows(cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    let last_row = cx.debug_bounds("r4").expect("the last row is drawn");
    gpui::point(last_row.center().x, last_row.bottom() + gpui::px(20.0))
}

#[gpui::test]
fn a_click_that_focuses_a_list_without_an_entry_tells_the_view_its_selection(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    let empty_area = below_the_right_lists_rows(cx);

    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    let told = selections(&port);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0.as_deref(), Some("r0"));
    assert!(
        told[0].1.is_some(),
        "the click is the user's move, so it is stamped as Tab's is"
    );

    press(cx, "down");
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    let sent = selections(&port);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].0.as_deref(),
        Some("r1"),
        "the arrows move the list the click focused"
    );
}

#[gpui::test]
fn a_click_on_the_focused_list_tells_the_view_nothing_again(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_two_lists(&port, true, cx);
    let empty_area = below_the_right_lists_rows(cx);
    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);

    cx.simulate_click(empty_area, gpui::Modifiers::none());
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert_eq!(selections(&port), []);
}

#[gpui::test]
fn a_click_on_the_active_list_that_changes_no_counted_stop_is_no_move(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    let last_row = cx.debug_bounds("l4").expect("the last row is drawn");

    cx.simulate_click(
        gpui::point(last_row.center().x, last_row.bottom() + gpui::px(20.0)),
        gpui::Modifiers::none(),
    );

    assert!(
        !launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .is_some_and(|open| open.selection_moved)
        }),
        "the left list is the active stop, its selection did not change"
    );
}

#[gpui::test]
fn a_tab_onto_another_stop_counts_as_the_users_move_and_one_onto_the_active_stop_does_not(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    let moved = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .is_some_and(|open| open.selection_moved)
        })
    };

    tab(cx);
    assert!(
        !moved(&launcher, cx),
        "the left list is the active stop, its selection did not change"
    );

    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(RIGHT));
    assert!(
        moved(&launcher, cx),
        "the right list's selection counts now"
    );
}

#[gpui::test]
fn the_focus_the_next_tree_takes_away_tells_the_view_the_selection_that_counts_again(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, true, cx);
    tab(cx);
    tab(cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();
    selections(&port);

    // A tree without the right list takes the focus away from it.
    let left_only = checked(Tree::from(DivProps {
        children: vec![pane(rows_list(
            "left",
            (0..5)
                .map(|n| opening_row(&format!("l{n}"), false))
                .collect(),
        ))],
        ..DivProps::default()
    }));
    port.deliver(1, tree_update(1, 2, (left_only, true), 0));
    settle(cx);
    cx.executor().advance_clock(SELECTION_DELAY);
    cx.run_until_parked();

    assert!(field_focused(&launcher, cx));
    let told = selections(&port);
    assert_eq!(
        told.last().and_then(|(key, _)| key.as_deref()),
        Some("l0"),
        "the active stop's selection counts again: {told:?}"
    );
}

#[gpui::test]
fn the_delete_key_runs_on_the_row_of_the_focused_second_list(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_two_lists(&port, false, cx);
    tab(cx);
    tab(cx);
    press(cx, "down");
    assert!(
        context_has(cx, slots::slot_context_key(Slot::Delete)),
        "the focused row fills Delete, the active one does not"
    );

    press(cx, "cmd-backspace");

    assert_eq!(
        activations(&port.calls()),
        [(1, "/#0/#1/right/r1".to_owned(), Slot::Delete)]
    );
    assert_eq!(selected_in(&launcher, RIGHT, cx).as_deref(), Some("r1"));
}

/// A list keyed `rows` of three rows above a grid keyed `emoji` of 30
/// cells; the list is the active stop.
fn list_above_grid() -> Arc<ViewTree> {
    let rows = (0..3)
        .map(|n| opening_row(&format!("r{n}"), false))
        .collect();
    let cells: Vec<_> = (0..30)
        .map(|n| opening_row(&format!("e{n}"), false))
        .collect();
    let grid = torchsnap_ui_kit::components::grid(torchsnap_ui_kit::components::Grid::new(
        "emoji",
        Line::sanitized("Emoji"),
        60.0,
        1.0,
        cells,
    ));
    checked(column(vec![pane(rows_list("rows", rows)), pane(grid)]))
}

#[gpui::test]
fn a_focused_grid_that_is_not_the_active_stop_takes_left_and_right(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, (list_above_grid(), false), 0));
    settle(cx);
    const GRID: &str = "view:1/#0/#1/emoji";
    tab(cx);
    tab(cx);
    assert_eq!(focused_stop(&launcher, cx).as_deref(), Some(GRID));
    assert!(context_has(cx, LEFT_RIGHT_TAKEN));

    press(cx, "right");

    assert_eq!(selected_in(&launcher, GRID, cx).as_deref(), Some("e1"));
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("r0"),
        "the active list stayed"
    );
}

// =========================================================
// A view's overlay
// =========================================================

use torchsnap_ui::overlay::modal::BEHIND_MODAL_HIDDEN_SELECTOR;

/// A list keyed `notes` of `n0` to `n4` in a pane, with `over` after it.
fn notes_under(over: Option<Tree>) -> Arc<ViewTree> {
    let rows = (0..5)
        .map(|n| opening_row(&format!("n{n}"), false))
        .collect();
    let mut children = vec![pane(rows_list("notes", rows))];
    children.extend(over);
    checked(column(children))
}

/// The UI tree path of the overlay `tree` shows.
fn overlay_path(tree: &ViewTree) -> String {
    tree.actions
        .overlay
        .as_ref()
        .expect("the tree shows an overlay")
        .path
        .clone()
}

fn dismisses(calls: &[ViewCall]) -> Vec<(u64, String)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Dismiss { version, path, .. } => Some((*version, path.clone())),
            _ => None,
        })
        .collect()
}

fn overlay_shows(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, _| launcher.overlay_open())
}

/// The dialog went with the gadget's answer to its dismiss: the field has
/// the focus and its keys reach the view again.
fn assert_back_in_the_view(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    assert!(!overlay_shows(launcher, cx));
    assert!(field_focused(launcher, cx), "the field took the focus back");
    let before = selected(launcher, cx);
    press(cx, "down");
    assert_ne!(selected(launcher, cx), before, "the arrows reach the list");
}

#[gpui::test]
fn escape_with_the_focus_on_the_field_dismisses_a_views_overlay(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let asking = notes_under(Some(delete_note_dialog(Some("Keep Note"))));
    port.deliver(1, update(1, 1, Some(asking.clone()), None, None, 0));
    settle(cx);
    launcher.update_in(cx, |launcher, window, cx| {
        window.focus(&launcher.input.focus_handle(cx), cx);
    });
    settle(cx);
    port.calls();

    escape(cx);

    assert_eq!(dismisses(&port.calls()), [(1, overlay_path(&asking))]);
    port.deliver(1, update(1, 2, Some(notes_under(None)), None, None, 0));
    settle(cx);
    assert_back_in_the_view(&launcher, cx);
}

/// The dialog's buttons had the focus and
/// the next tree took them away, the dialog still showing.
#[gpui::test]
fn escape_after_the_focused_buttons_of_a_views_overlay_went_dismisses_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    tab(cx);
    assert!(
        focused_stop(&launcher, cx).is_some(),
        "Tab reached the dialog's buttons"
    );
    let working = notes_under(Some(Tree::from(OverlayProps {
        label: Line::sanitized("Deleting"),
        dismiss: Some("keep".to_owned()),
        child: text("Deleting the note…"),
    })));
    port.deliver(1, update(1, 2, Some(working.clone()), None, None, 0));
    settle(cx);
    port.calls();

    escape(cx);

    assert_eq!(dismisses(&port.calls()), [(2, overlay_path(&working))]);
    port.deliver(1, update(1, 3, Some(notes_under(None)), None, None, 0));
    settle(cx);
    assert_back_in_the_view(&launcher, cx);
}

/// The stops of the view that have the focus after each of `steps`
/// presses of `key`; `None` is a press that left the view's stops for the
/// field or the footer.
fn walk_with(
    launcher: &Entity<Launcher>,
    key: &str,
    steps: usize,
    cx: &mut VisualTestContext,
) -> Vec<Option<String>> {
    (0..steps)
        .map(|_| {
            press_and_draw(cx, key);
            focused_stop(launcher, cx)
        })
        .collect()
}

/// Tab and Shift+Tab walk the stops of a view's overlay in a ring and
/// reach nothing else: not the field, not the footer, not the list behind
/// the scrim.
fn assert_overlay_keeps_tab(overlay: Tree, stops: usize, cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(notes_under(Some(overlay))), None, None, 0),
    );
    settle(cx);

    for key in ["tab", "shift-tab"] {
        let walk = walk_with(&launcher, key, stops * 2 + 1, cx);
        assert!(
            walk.iter().all(Option::is_some),
            "{key} left the overlay's stops: {walk:?}"
        );
        // `notes_under` puts the overlay second in the root column.
        assert!(
            walk.iter()
                .flatten()
                .all(|path| path.starts_with("view:1/#0/#1/")),
            "{key} reached the list behind the scrim: {walk:?}"
        );
        assert_eq!(
            walk[..=stops],
            walk[stops..],
            "{key} did not wrap within the overlay: {walk:?}"
        );
        let distinct: std::collections::HashSet<_> = walk.iter().collect();
        assert_eq!(distinct.len(), stops, "{key} skipped a stop: {walk:?}");
    }
}

/// The owner tells the renderer from its keyboard's walk that the view
/// shows an overlay, so the list behind the scrim takes no focus handle.
#[gpui::test]
fn the_stops_behind_a_views_overlay_take_no_focus_handle(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        let tree = open.shown_tree().expect("a tree");
        let walked = torchsnap_ui_kit::stops::Stops::of(&tree.tree, open.keyboard.root());
        assert!(
            !walked.behind_overlay().is_empty(),
            "the notes list stands behind the dialog"
        );
        for stop in walked.reachable() {
            assert!(
                open.keyboard.report.focus(stop.path()).is_some(),
                "the dialog's stop {} takes a handle",
                stop.path()
            );
        }
        for stop in walked.behind_overlay() {
            assert!(
                open.keyboard.report.focus(stop.path()).is_none(),
                "the stop {} behind the scrim took a handle",
                stop.path()
            );
        }
    });
}

/// The kit's dialog is one stop, its buttons in a tabgroup: Tab stays on
/// it instead of going on to the field.
#[gpui::test]
fn tab_stays_on_the_buttons_of_a_views_kit_dialog(cx: &mut TestAppContext) {
    assert_overlay_keeps_tab(delete_note_dialog(Some("Keep Note")), 1, cx);
}

/// An overlay of three lone buttons has three stops: from the last Tab
/// goes to the first and Shift+Tab from the first to the last.
#[gpui::test]
fn tab_wraps_from_the_last_stop_of_a_views_overlay_to_its_first(cx: &mut TestAppContext) {
    let buttons = Tree::from(OverlayProps {
        label: Line::sanitized("Pick one"),
        dismiss: Some("keep".to_owned()),
        child: Tree::from(DivProps {
            children: vec![tool("a"), tool("b"), tool("c")],
            ..DivProps::default()
        }),
    });
    assert_overlay_keeps_tab(buttons, 3, cx);
}

/// GPUI's test platform builds no accessibility tree; the card's wrapper
/// says what it hides. The overlay's dialog is drawn deferred, so it sits
/// beside the card for assistive technology, outside what is hidden.
#[gpui::test]
fn a_views_overlay_hides_the_rest_of_the_card_from_assistive_technology(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(notes_under(None)), None, None, 0));
    settle(cx);
    assert!(cx.debug_bounds(BEHIND_MODAL_HIDDEN_SELECTOR).is_none());
    let card = cx.debug_bounds("launcher-card");

    port.deliver(
        1,
        update(
            1,
            2,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    assert!(overlay_shows(&launcher, cx));
    assert!(
        cx.debug_bounds(BEHIND_MODAL_HIDDEN_SELECTOR).is_some(),
        "the card is hidden while the overlay shows"
    );
    assert!(
        cx.debug_bounds(torchsnap_ui::primitive::OVERLAY_DIALOG_SELECTOR)
            .is_some()
    );
    assert_eq!(
        cx.debug_bounds("launcher-card").map(|bounds| bounds.origin),
        card.map(|bounds| bounds.origin),
        "and did not move"
    );
    assert_eq!(
        area_height(cx),
        FULL_AREA,
        "the open dialog gives the five notes the whole area"
    );

    port.deliver(1, update(1, 3, Some(notes_under(None)), None, None, 0));
    settle(cx);
    assert!(cx.debug_bounds(BEHIND_MODAL_HIDDEN_SELECTOR).is_none());
    assert_eq!(
        cx.debug_bounds("launcher-card"),
        card,
        "and gives it back once the dialog is gone"
    );
}

#[gpui::test]
fn the_hosts_confirmation_hides_the_card_by_the_same_rule(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    settle(cx);
    assert!(waiting(&launcher, cx));
    assert!(cx.debug_bounds(BEHIND_MODAL_HIDDEN_SELECTOR).is_some());
}

#[gpui::test]
fn under_a_views_overlay_the_field_scrolls_nothing_behind_it(cx: &mut TestAppContext) {
    let detail = || {
        scroll_area(
            "detail",
            (0..60).map(|line| text(&format!("line {line}"))).collect(),
        )
        .scrolled_by_search_field()
    };
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let plain = checked(column(vec![notes_beside(detail())]));
    port.deliver(1, update(1, 1, Some(plain.clone()), None, None, 0));
    settle(cx);
    settle(cx);
    assert!(has_scroll_hint(&launcher, cx), "the detail overflows");
    assert!(context_has(cx, DETAIL_OVERFLOW));
    let pane = torchsnap_ui_kit::stops::Stops::of(&plain.tree, "view:1")
        .scrolled_by_search_field
        .expect("the detail scrolls from the field");
    let scrolled = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            let open = launcher.view.as_ref().expect("a view");
            open.keyboard
                .report
                .scroll_handle(&pane)
                .map_or(0.0, |handle| {
                    torchsnap_ui::scroll::handle_steps::scrolled(&handle)
                })
        })
    };

    let asking = column(vec![
        notes_beside(detail()),
        delete_note_dialog(Some("Keep Note")),
    ]);
    port.deliver(1, update(1, 2, Some(checked(asking)), None, None, 0));
    settle(cx);
    settle(cx);
    assert!(
        !has_scroll_hint(&launcher, cx),
        "the footer names no Scroll"
    );
    assert!(!context_has(cx, DETAIL_OVERFLOW));

    press(cx, "ctrl-d");
    settle(cx);
    assert_eq!(
        scrolled(&launcher, cx),
        0.0,
        "Ctrl+D moved the detail behind"
    );
}

/// The letters list of [`letters_list`] in a pane, under `over`.
fn letters_under(over: Option<Tree>) -> Arc<ViewTree> {
    let mut children = vec![pane(letters_list(0, 50))];
    children.extend(over);
    checked(column(children))
}

#[gpui::test]
fn the_row_selected_behind_a_views_overlay_stays_once_the_overlay_goes(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(letters_under(None)), None, None, 0));
    settle(cx);
    arrow_down_to(40, &launcher, cx);
    let selected_key_in = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher.view.as_ref()?.keyboard.selected_key_in("letters")
        })
    };

    let dialog = delete_note_dialog(Some("Keep Note"));
    port.deliver(
        1,
        update(1, 2, Some(letters_under(Some(dialog))), None, None, 0),
    );
    settle(cx);
    assert_eq!(
        selected_key_in(&launcher, cx).as_deref(),
        Some("l40"),
        "an excerpt asked for under the dialog centres on the row"
    );

    port.deliver(1, update(1, 3, Some(letters_under(None)), None, None, 0));
    settle(cx);
    assert_eq!(selected_index(&launcher, cx), Some(40));
    assert_eq!(selected_key_in(&launcher, cx).as_deref(), Some("l40"));
    let remembered = launcher.update_in(cx, |launcher, window, _| {
        launcher.view.as_ref()?.keyboard.remembered(Some(window))
    });
    assert_eq!(
        remembered,
        Some(RememberedItem {
            key_path: "letters".into(),
            key: "l40".into(),
        })
    );
}

#[gpui::test]
fn a_view_opened_under_a_views_overlay_remembers_the_row_behind_it(cx: &mut TestAppContext) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(letters_under(None)), None, None, 0));
    settle(cx);
    press(cx, "down down down");
    let dialog = delete_note_dialog(Some("Keep Note"));
    port.deliver(
        1,
        update(1, 2, Some(letters_under(Some(dialog))), None, None, 0),
    );
    settle(cx);

    open_from(&launcher, request("entry", ""), OpenOrigin::View, cx);

    let remembered = launcher.read_with(cx, |launcher, _| match launcher.stack.last() {
        Some(StackLevel::View { selected, .. }) => selected.clone(),
        other => panic!("the view is on the stack: {other:?}"),
    });
    assert_eq!(
        remembered,
        Some(RememberedItem {
            key_path: "letters".into(),
            key: "l3".into(),
        }),
        "the way back returns to the row, not to the dialog's button"
    );
}

// =========================================================
// Disabled actionables
// =========================================================

#[gpui::test]
fn return_and_a_slot_key_on_a_disabled_row_run_nothing(cx: &mut TestAppContext) {
    let mut off = opening_row("off", true);
    if let Primitive::Actionable(props) = &mut off {
        props.disabled = true;
    }
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let tree = checked(rows_list("notes", vec![off, opening_row("on", true)]));
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    assert_eq!(
        selected(&launcher, cx).as_deref(),
        Some("off"),
        "the arrows walk the rows by index, the disabled one too"
    );
    let footer = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .map(|open| open.footer_state(None, gpui::OperatingSystem::Mac))
            .expect("a view")
    });
    assert!(footer.primary.is_none(), "the footer offers nothing to run");
    assert!(
        !context_has(cx, slots::slot_context_key(Slot::Delete)),
        "Cmd+Backspace stays with the field"
    );

    press(cx, "enter");
    assert!(activations(&port.calls()).is_empty());
    press(cx, "down enter");
    assert_eq!(
        activations(&port.calls()),
        [(1, "/notes/on".to_owned(), Slot::Primary)]
    );

    // The key goes on to the field, which deletes the prefix.
    press(cx, "up cmd-backspace");
    assert!(activations(&port.calls()).is_empty());
}

// =========================================================
// Pictures across trees
// =========================================================

/// An 8 by 8 picture of one `colour`, as PNG bytes: square, unlike the
/// 80 by 60 point cells that show it, so a decoded picture that grew its
/// cell would change the box it is decoded for in every frame.
fn png_of(colour: [u8; 4]) -> Vec<u8> {
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(8, 8, image::Rgba(colour)))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    png
}

/// An unkeyed 80 by 60 point cell showing the picture `key`, so the cell's
/// path is its position.
fn picture_cell(key: &str) -> Tree {
    use torchsnap_ui_kit::primitives::{Alt, ImageProps, Sizing};
    use torchsnap_ui_kit::{Dimensions, Size};

    let picture = Tree::from(ImageProps {
        source: ImageSource::Key(key.to_owned()),
        alt: Alt::Text(Line::sanitized("A picture")),
        fit: Default::default(),
    });
    Tree::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Points(80.0),
                height: Size::Points(60.0),
            },
            ..Sizing::default()
        },
        children: vec![picture],
        ..DivProps::default()
    })
}

/// The first frame of a new tree is drawn by an owner built from the
/// frame before, whose picture at the cell's path was another one. The
/// owner hands out the new source's decode for that box, never the old
/// picture.
#[gpui::test]
fn a_cell_swapped_to_another_decoded_picture_draws_it_in_the_frame_of_the_swap(
    cx: &mut TestAppContext,
) {
    use torchsnap_ui::primitive::{Picture, TreeOwner as _};

    let (red, blue) = (png_of([255, 0, 0, 255]), png_of([0, 0, 255, 255]));
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(
                1,
                1,
                Some(checked(column(vec![picture_cell("a"), picture_cell("b")]))),
                None,
                None,
                0,
            ),
            &[("a", &red), ("b", &blue)],
        ),
    );
    settle(cx);

    let swapped = checked(column(vec![picture_cell("b")]));
    let (drawn, decoded) = launcher.update_in(cx, |launcher, window, cx| {
        let open = launcher.view.as_ref().expect("the view is open");
        let requests = owner::image_requests(&open.keyboard.report, window.scale_factor());
        let shown = launcher
            .content_images
            .read(cx)
            .shown(&open.session.gadget, &open.images);
        let decoded = requests
            .iter()
            .find(|(path, _)| path.as_ref() == "view:1/#0/#1/#0")
            .and_then(|(_, request)| match shown.get(request) {
                Some(crate::views::content_images::ShownImage::Ready(picture)) => {
                    Some(Arc::clone(picture))
                }
                _ => None,
            })
            .expect("the second cell's picture is decoded");
        let owner = launcher.view_owner(cx.weak_entity(), 2, swapped, window, cx);
        let drawn = owner.image("view:1/#0/#0/#0", &ImageSource::Key("b".into()));
        (drawn, decoded)
    });
    assert!(
        matches!(&drawn, Picture::Ready(picture) if Arc::ptr_eq(picture, &decoded)),
        "the first cell draws b's decode, not a's: {drawn:?}"
    );
}

/// A picture the launcher already holds, decoded or failed, shows in the
/// frame after the one that first drew its box, without waiting for an
/// unrelated redraw. A source the session holds no bytes of has failed at
/// once, so its placeholder shows still and in full.
#[gpui::test]
fn a_picture_already_known_shows_in_the_frame_after_its_first(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_images(
            update(
                1,
                1,
                Some(checked(column(vec![picture_cell("never-sent")]))),
                None,
                None,
                0,
            ),
            &[],
        ),
    );
    cx.run_until_parked();

    let tint = cx.update(|_, cx| {
        torchsnap_ui::theme::palette(cx)
            .placeholder
            .opacity(torchsnap_ui::loading::SKELETON_OPACITY)
    });
    let failed_shows = cx.update(|window, _| {
        torchsnap_ui::test_support::quads::painted_quads(window)
            .iter()
            .any(|quad| quad.background.as_solid() == Some(tint))
    });
    assert!(failed_shows, "the failed picture's placeholder shows");
}

// =========================================================
// Tab under a view's overlay
// =========================================================

/// GPUI's Tab walks every focus handle of the card that is a tab stop.
/// Under a view's overlay it reaches only the overlay's stops and the
/// search field, never the list behind the scrim.
#[gpui::test]
fn tab_under_a_views_overlay_never_reaches_a_stop_behind_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(notes_under(Some(delete_note_dialog(Some("Keep Note"))))),
            None,
            None,
            0,
        ),
    );
    settle(cx);

    let mut reached = Vec::new();
    for _ in 0..6 {
        tab(cx);
        reached.extend(focused_stop(&launcher, cx));
    }
    for _ in 0..6 {
        press_and_draw(cx, "shift-tab");
        reached.extend(focused_stop(&launcher, cx));
    }
    assert!(!reached.is_empty(), "Tab reached the dialog's buttons");
    assert!(
        reached.iter().all(|path| path.contains("/delete-note/")),
        "only the dialog's stops: {reached:?}"
    );
}

// =========================================================
// What a frame of the view shares
// =========================================================

/// A clock that notes, whenever a frame asks it the time, how many hold
/// the tree it was given.
#[derive(Default)]
struct SharingClock {
    tree: Mutex<Option<Arc<Primitive<String>>>>,
    holders: Mutex<Vec<usize>>,
}

impl torchsnap_ui::text::time_format::TimeSource for SharingClock {
    fn now(&self) -> torchsnap_ui::text::time_format::Now {
        if let Some(tree) = &*self.tree.lock().expect("not poisoned") {
            self.holders
                .lock()
                .expect("not poisoned")
                .push(Arc::strong_count(tree));
        }
        torchsnap_ui::text::time_format::Now {
            unix_seconds: 1_764_201_600,
            utc_offset_seconds: 0,
        }
    }
}

/// A date, which a frame writes out with the owner's clock as it draws it.
fn a_date() -> Tree {
    Tree::from(torchsnap_ui_kit::primitives::TimeProps {
        unix_seconds: 1_764_201_600,
        style: torchsnap_ui_kit::tokens::TimeStyle::Date,
        ..Default::default()
    })
}

#[gpui::test]
fn a_frame_of_the_view_draws_the_hosts_tree_without_copying_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    let clock = Arc::new(SharingClock::default());
    launcher.update(cx, |launcher, _| launcher.time_source = clock.clone());
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(checked(column(vec![a_date()]))), None, None, 0),
    );
    settle(cx);

    let tree = launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        let (_, tree) = open.tree.as_ref().expect("a tree");
        Arc::clone(&tree.tree)
    });
    let between_frames = Arc::strong_count(&tree);
    *clock.tree.lock().expect("not poisoned") = Some(tree);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    let holders = clock.holders.lock().expect("not poisoned").clone();
    assert!(!holders.is_empty(), "a frame drew the date");
    assert!(
        holders.iter().all(|&holders| holders == between_frames + 1),
        "the frame's element holds the launcher's tree, {between_frames} holders \
         between frames: {holders:?}"
    );
}

#[gpui::test]
fn a_views_picture_icons_are_walked_once_per_tree(cx: &mut TestAppContext) {
    let icon = |file: &str| {
        Tree::from(torchsnap_ui_kit::primitives::IconProps {
            icon: torchsnap_ui_kit::Icon::AssetIcon(file.into()),
            size: torchsnap_ui_kit::tokens::IconSize::Lg,
            color: torchsnap_ui_kit::tokens::Color::Text,
            color_in: Default::default(),
            label: None,
        })
    };
    let icons = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            Arc::clone(&launcher.view.as_ref().expect("the view is open").tree_icons)
        })
    };
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(checked(column(vec![icon("a.png")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    let first = icons(&launcher, cx);
    assert_eq!(
        first
            .iter()
            .map(|(icon, side)| (format!("{icon:?}"), *side))
            .collect::<Vec<_>>(),
        [(r#"AssetIcon("a.png")"#.to_owned(), 28.0)]
    );

    cx.update(|window, _| window.refresh());
    settle(cx);
    assert!(
        Arc::ptr_eq(&first, &icons(&launcher, cx)),
        "the frames share one walk"
    );

    port.deliver(
        1,
        update(
            1,
            2,
            Some(checked(column(vec![icon("b.png")]))),
            None,
            None,
            0,
        ),
    );
    settle(cx);
    let second = icons(&launcher, cx);
    assert_eq!(second.len(), 1);
    assert_ne!(second[0].0, first[0].0, "a new tree is walked again");
}

/// A move event of the pointer at (`x`, `y`) over the fruit row `key` of
/// session 1.
fn point_at(launcher: &Entity<Launcher>, key: &str, x: f32, y: f32, cx: &mut VisualTestContext) {
    let path = format!("view:1/fruit/{key}");
    launcher.update(cx, |launcher, cx| {
        launcher.point_view(
            SessionId(1),
            &path,
            gpui::point(gpui::px(x), gpui::px(y)),
            None,
            cx,
        );
    });
}

#[gpui::test]
fn a_move_event_at_the_same_position_leaves_the_selection_the_keyboard_set(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));

    // The list scrolled under the still pointer: cherry is under it now.
    point_at(&launcher, "cherry", 10.0, 10.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_move_to_a_new_position_over_another_actionable_selects_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");

    point_at(&launcher, "cherry", 10.0, 40.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
}

#[gpui::test]
fn a_move_inside_the_actionable_the_pointer_is_over_leaves_the_keyboards_selection(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");

    point_at(&launcher, "apple", 12.0, 11.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
}

#[gpui::test]
fn a_new_tree_lets_the_next_move_select_what_is_under_the_pointer(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    point_at(&launcher, "apple", 10.0, 10.0, cx);
    press(cx, "down");
    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["apple", "banana", "cherry"], false), 0),
    );
    settle(cx);

    point_at(&launcher, "apple", 12.0, 11.0, cx);

    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
}

// =========================================================
// A selected entry's query preview
// =========================================================

/// A fruit list whose rows carry the given previews, a row's last flag
/// disabling it. The first row has a preview, as an emoji picker's first
/// cell has, and the third has none, as the calculator's live result has
/// none.
fn previewed_tree() -> (Arc<ViewTree>, bool) {
    let rows = [
        ("apple", Some("1+1"), false),
        ("banana", Some("12*7"), false),
        ("cherry", None, false),
        ("durian", Some("9"), true),
    ]
    .into_iter()
    .map(|(key, preview, disabled)| {
        let mut entry = list_entry(ListEntry {
            actions: Actions::new().primary("Paste", format!("paste {key}")),
            query_preview: preview.map(Line::sanitized),
            ..ListEntry::new(key, Line::sanitized(key))
        });
        if let Primitive::Actionable(props) = &mut entry {
            props.disabled = disabled;
        }
        entry
    })
    .collect();
    (checked(rows_list("fruit", rows)), false)
}

/// A launcher on `=` with the previewed fruit as its first tree. The
/// field holds "=" and the selection rests on the first row, which the
/// user did not choose.
fn on_previewed<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, previewed_tree(), 0));
    settle(cx);
    port.calls();
    (launcher, cx)
}

/// What the field would show instead of its own text.
fn preview(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        let text = launcher.input.read(cx).text();
        launcher
            .view
            .as_ref()?
            .query_preview(text, None)
            .map(|preview| preview.to_string())
    })
}

fn view_query(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().map(|open| open.query.clone())
    })
}

fn escape_hint(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| launcher.escape_hint(false, None, cx))
}

#[gpui::test]
fn a_new_view_selects_its_first_entry_without_previewing_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    assert_eq!(preview(&launcher, cx), None, "the user chose nothing yet");
    assert_eq!(field(&launcher, cx), "=");
}

#[gpui::test]
fn moving_onto_an_entry_previews_it_behind_the_prefix_without_a_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(preview(&launcher, cx).as_deref(), Some("=12*7"));
    assert_eq!(
        field(&launcher, cx),
        "=",
        "the field's text stays the query"
    );
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
    assert_eq!(sends(&port.calls()), [], "the view heard nothing");

    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(preview(&launcher, cx), None, "no preview on this entry");

    press(cx, "up");
    press(cx, "up");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("apple"));
    assert_eq!(
        preview(&launcher, cx).as_deref(),
        Some("=1+1"),
        "moved back"
    );
}

#[gpui::test]
fn a_disabled_entry_has_no_preview(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    press(cx, "down");
    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("durian"));
    assert_eq!(preview(&launcher, cx), None);
}

#[gpui::test]
fn the_first_edit_adopts_the_preview_and_sends_one_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");

    cx.simulate_input("+1");
    cx.run_until_parked();

    assert_eq!(field(&launcher, cx), "=12*7+1");
    assert_eq!(
        sends(&port.calls()),
        [
            ViewInput::Query("12*7+".into()),
            ViewInput::Query("12*7+1".into())
        ],
        "one query per typed character, as without a preview"
    );
    assert_eq!(view_query(&launcher, cx).as_deref(), Some("12*7+1"));
    assert_eq!(preview(&launcher, cx), None);
}

#[gpui::test]
fn the_entry_of_the_old_tree_does_not_preview_over_the_typed_text(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    cx.simulate_input("x");
    cx.run_until_parked();
    port.calls();
    assert_eq!(preview(&launcher, cx), None, "typing ends the preview");

    // The new tree has not arrived. A move selects a row of the old one,
    // whose preview would cover "=12*7x".
    press(cx, "down");
    assert_eq!(preview(&launcher, cx), None);
    assert_eq!(field(&launcher, cx), "=12*7x");
}

#[gpui::test]
fn a_cursor_key_adopts_the_preview_silently_and_the_list_keeps_moving(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");

    press(cx, "left");
    assert_eq!(field(&launcher, cx), "=12*7");
    assert_eq!(sends(&port.calls()), [], "a move is no edit");
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
    assert_eq!(preview(&launcher, cx), None, "the field holds its own text");

    press(cx, "down");
    assert_eq!(selected(&launcher, cx).as_deref(), Some("cherry"));
    assert_eq!(
        field(&launcher, cx),
        "=12*7",
        "the list moves, the text stays"
    );
    assert_eq!(preview(&launcher, cx), None);

    // The cursor stands before the 7, so the edit removes the star.
    press(cx, "backspace");
    assert_eq!(field(&launcher, cx), "=127");
    assert_eq!(sends(&port.calls()), [ViewInput::Query("127".into())]);
}

#[gpui::test]
fn escape_dismisses_a_shown_preview_until_the_selection_moves(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    set_escape_mode(&launcher, EscapeMode::Prefix, cx);
    press(cx, "down");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::RestoreQuery);
    assert_eq!(escape_hint(&launcher, cx), "Show search");

    escape(cx);
    assert_eq!(preview(&launcher, cx), None);
    assert_eq!(field(&launcher, cx), "=");
    assert_eq!(sends(&port.calls()), []);
    assert_eq!(selected(&launcher, cx).as_deref(), Some("banana"));
    assert_eq!(
        outcome(&launcher, cx),
        EscapeOutcome::RemovePrefix,
        "the next press does what the mode says"
    );

    press(cx, "up");
    assert_eq!(preview(&launcher, cx).as_deref(), Some("=1+1"));
}

#[gpui::test]
fn escape_after_a_silent_adoption_puts_the_query_back_without_telling_the_view(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    press(cx, "left");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::RestoreQuery);

    escape(cx);

    assert_eq!(field(&launcher, cx), "=");
    assert_eq!(sends(&port.calls()), []);
    assert_eq!(view_query(&launcher, cx).as_deref(), Some(""));
}

#[gpui::test]
fn a_new_query_clears_the_move_and_the_dismissal(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_previewed(&port, cx);
    press(cx, "down");
    escape(cx);

    type_query(&launcher, "=b", cx);
    assert_eq!(view_query(&launcher, cx).as_deref(), Some("b"));
    assert_eq!(preview(&launcher, cx), None);
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view is open");
        assert!(!open.selection_moved && !open.preview_dismissed);
    });
}

// =========================================================
// The footer's hints run what their keys run when clicked
// =========================================================

/// A label that, in five hints, leaves no room for the Escape hint after
/// them.
const WIDE_LABEL: &str = "a label wide enough to push the hints behind it off the line";

/// One book whose five other slots all carry `WIDE_LABEL`. The card is one
/// row high, and the list of the hidden hints reaches out of it.
fn wide_view() -> Arc<ViewTree> {
    let wide = |command: &str| torchsnap_ui_kit::Action::labeled(WIDE_LABEL, command.to_owned());
    checked(rows_list(
        "books",
        vec![list_entry(ListEntry {
            actions: Actions::new()
                .primary("Open", "open dune".to_owned())
                .secondary(WIDE_LABEL, "second dune".to_owned())
                .copy(wide("copy dune"))
                .reveal(wide("reveal dune"))
                .delete(wide("delete dune"))
                .open_settings(wide("settings dune")),
            ..ListEntry::new("dune", Line::sanitized("dune"))
        })],
    ))
}

fn on_wide_view<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(1, 1, Some(wide_view()), Vec::new(), Origin::Launcher),
    );
    settle(cx);
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn the_escape_hint_of_a_view_runs_cancel_when_clicked(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_wide_view(&port, cx);
    let hints = launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher.view_footer(in_content, Some(window), cx).hints
    });
    let escape = hints.last().expect("the footer ends in Escape's hint");
    assert_eq!(
        escape.action,
        Some(torchsnap_ui::layout::HintAction::new(
            super::super::actions::Cancel
        ))
    );
}

#[gpui::test]
fn the_scroll_hint_of_a_view_runs_scroll_down_when_clicked(cx: &mut TestAppContext) {
    let (_, launcher, cx) = on_list_with_detail(60, cx);
    let hints = launcher.read_with(cx, |launcher, cx| {
        launcher.view_footer(false, None, cx).hints
    });
    let scroll = hints
        .iter()
        .find(|hint| hint.label == "Scroll")
        .expect("a long detail has a Scroll hint");
    assert_eq!(
        scroll.action,
        Some(torchsnap_ui::layout::HintAction::new(
            super::super::actions::ScrollDetail(true)
        ))
    );
}

#[gpui::test]
fn in_a_view_the_hidden_escape_row_does_what_escape_does(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_wide_view(&port, cx);
    assert_eq!(field(&launcher, cx), "=");
    let more = cx
        .debug_bounds("launcher-footer-more")
        .expect("the wide labels hide hints");
    cx.simulate_mouse_move(more.center(), None, gpui::Modifiers::none());
    let last_row = (0..6)
        .rev()
        .find_map(|index| {
            let name: &'static str = Box::leak(format!("launcher-footer-hidden-{index}").into());
            cx.debug_bounds(name)
        })
        .expect("the list holds rows");

    cx.simulate_click(last_row.center(), gpui::Modifiers::none());
    cx.run_until_parked();

    // As Escape on a prefix view: the whole field goes and the view closes.
    assert_eq!(field(&launcher, cx), "");
    assert!(launcher.read_with(cx, |launcher, _| launcher.view.is_none()));
}

// =========================================================
// The trace of the round trip (`view.trace`)
// =========================================================

/// Types the prefix, lets the gadget answer, draws the frames, then types
/// more text: one open and one query.
fn drive_an_open_and_a_query(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(tree(&["milk"])), None, None, 0));
    settle(cx);
    type_query(&launcher, "=2+", cx);
}

fn recorded() -> Vec<torchsnap_control::view_trace::Event> {
    crate::view_trace::read(None).expect("reads").events
}

#[gpui::test]
fn an_open_and_a_query_record_their_steps_in_order(cx: &mut TestAppContext) {
    use crate::view_trace::Step;
    crate::view_trace::set_enabled(true);

    drive_an_open_and_a_query(cx);
    let events = recorded();
    crate::view_trace::set_enabled(false);

    // The frames between the steps depend on how often the window drew,
    // so the order is pinned on the steps of the keystroke and the tree.
    let keystrokes: Vec<_> = events
        .iter()
        .filter(|event| !matches!(event.step, Step::PanelStarted | Step::Prepainted))
        .map(|event| (event.step, event.query.as_deref(), event.version))
        .collect();
    assert_eq!(
        keystrokes,
        [
            (Step::TextChanged, Some("="), None),
            (Step::OpenSent, Some(""), None),
            (Step::TreeReceived, None, Some(1)),
            (Step::TextChanged, Some("=2+"), None),
            (Step::QuerySent, Some("2+"), None),
        ]
    );
    let tree = events
        .iter()
        .position(|event| event.step == Step::TreeReceived)
        .expect("the tree was taken");
    let frame = events
        .iter()
        .position(|event| event.step == Step::Prepainted)
        .expect("the tree's frame was laid out");
    assert!(frame > tree, "the frame that shows the tree follows it");
    assert!(
        events[tree..frame]
            .iter()
            .any(|event| event.step == Step::PanelStarted),
        "the panel is built between the tree and its layout"
    );
    assert_eq!(events[frame].version, Some(1));
    assert!(
        events.windows(2).all(|pair| pair[0].seq + 1 == pair[1].seq),
        "the steps are numbered without a gap"
    );
}

#[gpui::test]
fn nothing_is_recorded_while_the_view_trace_is_off(cx: &mut TestAppContext) {
    crate::view_trace::set_enabled(false);

    drive_an_open_and_a_query(cx);

    assert!(recorded().is_empty());
    assert_eq!(crate::view_trace::read(None).expect("reads").next, 0);
}

/// The notice of a gadget, for tests of the card's controls.
fn clipboard_notice() -> notice_bar::Notice {
    notice_bar::Notice::Gadget(notice_bar::GadgetProblem {
        key: "clipboard-manager".to_owned(),
        name: "Clipboard".to_owned(),
        line: "Clipboard could not start".to_owned(),
        crashed: false,
    })
}
