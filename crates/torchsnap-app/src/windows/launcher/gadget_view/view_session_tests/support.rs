// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The helpers and doubles that several modules of these tests share.

use super::super::*;
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    IconBytes, LauncherPort, OpenRefused, PostAction, ResultSource, SearchHandle, SearchMessage,
    SearchSink, SessionId, SourcedEntry, UpdateEntry, ViewSink,
};
use crate::test_support::hits;
use crate::test_support::ids::gid;
use crate::test_support::views::{ViewCall, ViewRecorder, ViewSession};
use crate::windows::launcher::components::notice_bar;
use crate::windows::launcher::escape::EscapeOutcome;
use crate::windows::launcher::gadget_view::stack::{OpenOrigin, RequestedView};
use crate::windows::launcher::lifecycle::LauncherServices;
use crate::windows::launcher::{CHANGE_DELAY, Launcher};
use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use torchsnap_base::error::SharedError;
use torchsnap_base::settings::keys::{EscapeMode, LauncherEscape};
use torchsnap_gadget_manifest::{EntryRef, GadgetId};
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_gadget_services::host_api::views::ParsedMarkdown;
use torchsnap_ui::primitive::report::FocusedStop;
use torchsnap_ui_kit::components::{
    Button, List, ListEntry, ListWithDetail, Share, Subtitle, button, list, list_entry,
    list_with_detail, scroll_area,
};
use torchsnap_ui_kit::primitives::{DivProps, TextProps};
use torchsnap_ui_kit::text::{Block, Line};
use torchsnap_ui_kit::{Actions, Primitive, Slot};

// =========================================================
// A port with views
// =========================================================

/// Routes scripted prefixes to views, records every view call and every
/// search, and hands each session's sink to the test.
#[derive(Default)]
pub(super) struct ViewPort {
    pub(super) routes: Vec<(String, String, String)>,
    pub(super) refuse_opens: bool,
    /// Prefixes that lead to a gadget's search.
    pub(super) search_prefixes: Vec<String>,
    /// What every search answers.
    pub(super) entries: Vec<SourcedEntry>,
    /// The prefix each view declares, by gadget and view.
    pub(super) declared: Vec<(String, String, String)>,
    /// Views the gadget does not describe.
    pub(super) missing: Vec<String>,
    /// Refuses an open while a session the launcher has not closed is
    /// live, as the host's lane does (`OpenRefused::AlreadyOpen`).
    pub(super) one_live_session: bool,
    pub(super) state: Mutex<PortState>,
    /// The sessions opened and what the launcher asked of each.
    pub(super) views: ViewRecorder,
}

#[derive(Default)]
pub(super) struct PortState {
    pub(super) searches: Vec<String>,
    /// Refuses every open from now on, as a gadget that stopped running.
    pub(super) refusing: bool,
    pub(super) routes_asked: usize,
}

impl ViewPort {
    pub(super) fn with_routes(routes: &[(&str, &str, &str)], refuse_opens: bool) -> Arc<Self> {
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

    pub(super) fn state(&self) -> std::sync::MutexGuard<'_, PortState> {
        self.state
            .lock()
            .expect("no test thread panics while holding the lock")
    }

    pub(super) fn calls(&self) -> Vec<ViewCall> {
        self.views.take_calls()
    }

    pub(super) fn searches(&self) -> Vec<String> {
        std::mem::take(&mut self.state().searches)
    }

    pub(super) fn deliver(&self, id: u64, message: ViewMessage) {
        assert!(
            self.views.deliver(SessionId(id), message),
            "the session was opened"
        );
    }
}

impl LauncherPort for ViewPort {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.state().searches.push(query);
        if !self.entries.is_empty() {
            sink(SearchMessage::Results {
                source: ResultSource::Gadget { id: gid("test") },
                entries: hits::answered(self.entries.clone()),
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

    fn icon_bytes(&self, _: &EntryIcon) -> Option<IconBytes> {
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
    ) -> Result<Box<dyn ViewHandle>, OpenRefused> {
        if self.refuse_opens {
            return Err(OpenRefused::Closed);
        }
        if self.missing.contains(&request.view) {
            return Err(OpenRefused::NoSuchView(request.view.clone()));
        }
        if self.state().refusing {
            return Err(OpenRefused::Closed);
        }
        if self.one_live_session && !self.views.open_sessions().is_empty() {
            return Err(OpenRefused::AlreadyOpen);
        }
        Ok(self.views.open(gadget, request, sink))
    }
}

// =========================================================
// Helpers
// =========================================================

pub(super) fn launcher<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    launcher_over(port.clone(), cx)
}

/// The launcher over any port, not only a [`ViewPort`].
pub(super) fn launcher_over(
    port: Arc<dyn LauncherPort>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = crate::windows::launcher::view::tests::test_settings(cx);
        let services = LauncherServices::without_gadgets(port, launcher_session, settings, cx)
            .on_test_executor();
        cx.set_global(services);
    });
    cx.add_window_view(Launcher::new)
}

pub(super) fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
    cx.run_until_parked();
}

/// Draws the frames a new tree or a move asks for: the renderer lays the
/// tree out, a list or grid takes its size in the frame after its first,
/// and the report of a frame is complete once it was drawn.
pub(super) fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

pub(super) fn calc() -> Arc<ViewPort> {
    ViewPort::with_routes(
        &[("=", "calculator", "calc"), ("==", "calculator", "entry")],
        false,
    )
}

pub(super) fn session(id: u64) -> ViewSession {
    ViewSession {
        gadget: gid("calculator"),
        id: SessionId(id),
    }
}

pub(super) type Tree = Primitive<String>;

/// `tree` as the host passes a tree its check took, with every markdown
/// node parsed and every link of it kept.
pub(super) fn checked(tree: Tree) -> Arc<ViewTree> {
    Arc::new(ViewTree::from_checked(tree, parsed, |_| HashMap::new()))
}

/// The host's parse of the markdown nodes `sources`, by path: each
/// document, and its links in reading order.
pub(super) fn parsed(sources: &[(String, &str)]) -> ParsedMarkdown {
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
pub(super) fn row(key: &str, title: &str, actions: Actions<String>) -> Tree {
    list_entry(ListEntry {
        actions,
        ..ListEntry::new(key, Line::sanitized(title))
    })
}

/// A list keyed `key` of `rows`.
pub(super) fn rows_list(key: &str, rows: Vec<Tree>) -> Tree {
    list(List::new(key, Line::sanitized(key), rows))
}

/// `children` one above the other in an unkeyed `div` that fills the
/// view's height.
pub(super) fn column(children: Vec<Tree>) -> Tree {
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
pub(super) fn keyed(key: &str, child: Tree) -> Tree {
    Tree::from(DivProps {
        key: Some(key.into()),
        children: vec![child],
        ..DivProps::default()
    })
}

pub(super) fn text(content: &str) -> Tree {
    Tree::from(TextProps {
        text: Block::sanitized(content),
        ..TextProps::default()
    })
}

/// A list keyed `notes` of `notes`, each keyed and titled by its name.
pub(super) fn tree(notes: &[&str]) -> Arc<ViewTree> {
    checked(rows_list(
        "notes",
        notes
            .iter()
            .map(|note| row(note, note, Actions::new()))
            .collect(),
    ))
}

pub(super) fn update(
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

pub(super) fn opened_query(calls: &[ViewCall]) -> Vec<(String, String)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(_, request) => Some((request.view.clone(), request.query.clone())),
            _ => None,
        })
        .collect()
}

// =========================================================
// The trace of the round trip (`view.trace`)
// =========================================================

/// The notice of a gadget, for tests of the card's controls.
pub(super) fn clipboard_notice() -> notice_bar::Notice {
    notice_bar::Notice::Gadget(notice_bar::GadgetProblem {
        key: "clipboard-manager".to_owned(),
        name: "Clipboard".to_owned(),
        line: "Clipboard could not start".to_owned(),
        crashed: false,
    })
}

// =========================================================
// The selection and its rest
// =========================================================

/// A list keyed `fruit`: a row keyed `result`, titled `result`, that
/// copies, above a row for each of `fruit` that pastes it; `cherry` can be
/// deleted too.
pub(super) fn fruit_view(result: &str, fruit: &[&str]) -> Arc<ViewTree> {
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

/// The fruit view under the result `4`, and whether the view asks for
/// the selection.
pub(super) fn calc_tree(fruit: &[&str], subscribes: bool) -> (Arc<ViewTree>, bool) {
    (fruit_view("4", fruit), subscribes)
}

pub(super) fn tree_update(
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
pub(super) fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref()?.keyboard.current(None)?.key
    })
}

/// A launcher on `=` with the fruit tree as its first tree.
pub(super) fn on_fruit<'a>(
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

/// The selections sent since the last look, each with its stamp.
pub(super) fn selections(port: &ViewPort) -> Vec<(Option<String>, Option<u64>)> {
    let calls = port.calls();
    let stamps = port.views.take_send_stamps();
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
pub(super) fn told_selections(port: &ViewPort) -> Vec<Option<(String, String)>> {
    port.views.take_send_stamps();
    port.calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Send(_, ViewInput::Selected(selection)) => {
                Some(selection.map(|told| (told.stop_key_path, told.key)))
            }
            _ => None,
        })
        .collect()
}

// =========================================================
// The selection that counts
// =========================================================

/// Whether a key context on the focus path, as the last frame left them,
/// holds `key`. The bindings and the launcher's slot keys go by them.
pub(super) fn context_has(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains(key))
    })
}

/// A row keyed `key` that opens itself and, with `delete`, deletes itself.
pub(super) fn opening_row(key: &str, delete: bool) -> Tree {
    let actions = Actions::new().primary("Open", format!("open {key}"));
    let actions = if delete {
        actions.delete(format!("delete {key}"))
    } else {
        actions
    };
    row(key, key, actions)
}

// =========================================================
// Escape and the view stack
// =========================================================

pub(super) fn field(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.input.read(cx).text().to_string()
    })
}

pub(super) fn outcome(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> EscapeOutcome {
    launcher.read_with(cx, |launcher, cx| launcher.escape_outcome(false, None, cx))
}

pub(super) fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
}

pub(super) fn set_escape_mode(
    launcher: &Entity<Launcher>,
    mode: EscapeMode,
    cx: &mut VisualTestContext,
) {
    launcher.update(cx, |_, cx| {
        let settings = lifecycle::services(cx).settings.clone();
        settings.update(cx, |settings, cx| settings.set::<LauncherEscape>(mode, cx));
    });
}

pub(super) fn rows(titles: &[&str]) -> Vec<SourcedEntry> {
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
pub(super) fn stack_port() -> Arc<ViewPort> {
    Arc::new(ViewPort {
        routes: vec![("=".into(), "calculator".into(), "calc".into())],
        search_prefixes: vec![":".into()],
        entries: rows(&["alpha", "beta", "gamma"]),
        declared: vec![("calculator".into(), "calc".into(), "=".into())],
        ..ViewPort::default()
    })
}

pub(super) fn request(view: &str, query: &str) -> RequestedView {
    RequestedView {
        gadget: gid("calculator"),
        view: view.into(),
        argument: None,
        query: query.into(),
    }
}

pub(super) fn open_from(
    launcher: &Entity<Launcher>,
    view: RequestedView,
    origin: OpenOrigin,
    cx: &mut VisualTestContext,
) {
    launcher.update_in(cx, |launcher, window, cx| {
        let stamp = lifecycle::interaction(cx).bump();
        launcher.open_requested_view(view, origin, stamp, window, cx);
    });
    cx.run_until_parked();
}

pub(super) fn opened(calls: &[ViewCall]) -> Vec<OpenView> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(_, request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

// =========================================================
// Running a view's actions and the dwell
// =========================================================

/// Who caused the call an update answers, as the host's lane tells it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Origin {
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
pub(super) fn view_update(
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
pub(super) fn stamp_of(
    launcher: &Entity<Launcher>,
    back: u64,
    cx: &mut VisualTestContext,
) -> UserStamp {
    let latest = launcher.update(cx, |_, cx| lifecycle::interaction(cx).current());
    UserStamp {
        value: latest - back,
        user_event_at: Instant::now(),
    }
}

pub(super) fn latest(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> u64 {
    launcher.update(cx, |_, cx| lifecycle::interaction(cx).current())
}

pub(super) fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

pub(super) fn activations(calls: &[ViewCall]) -> Vec<(u64, String, Slot)> {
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
pub(super) fn click(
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
pub(super) fn on_fruit_view<'a>(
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

// =========================================================
// A view's effects in the launcher
// =========================================================

pub(super) fn sends(calls: &[ViewCall]) -> Vec<ViewInput> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Send(_, input) => Some(input.clone()),
            _ => None,
        })
        .collect()
}

/// The launcher as the app shows it, with `port` behind it.
pub(super) fn shown_launcher(
    port: &Arc<ViewPort>,
    cx: &mut TestAppContext,
) -> (gpui::WindowHandle<Launcher>, torchsnap_platform::fake::Fake) {
    use crate::shell::registry;
    use crate::shell::spec::OpenRequest;

    let fake = torchsnap_platform::fake::Fake::new();
    fake.main_thread().install();
    cx.update(|cx| {
        crate::app::keymap::bind(gpui::OperatingSystem::Mac, cx);
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = crate::windows::launcher::view::tests::test_settings(cx);
        let services =
            LauncherServices::without_gadgets(port.clone(), launcher_session, settings, cx)
                .on_test_executor();
        cx.set_global(services);
        registry::register::<Launcher>(cx);
    });
    crate::shell::testing::open(OpenRequest::Launcher, cx).expect("the launcher opens");
    let handle = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
    cx.update(|cx| {
        handle
            .update(cx, |_, window, _| window.activate_window())
            .expect("the window exists");
    });
    cx.run_until_parked();
    (handle, fake)
}

// =========================================================
// Confirming a destructive action
// =========================================================

/// A list keyed `books` of `books`, each opening and with a destructive
/// Delete; `subtitle` is what each row reads below its title.
pub(super) fn trash_view(books: &[&str], subtitle: &str) -> Arc<ViewTree> {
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

pub(super) fn book_row(key: &str) -> String {
    format!("/books/{key}")
}

pub(super) fn set_confirm_destructive(
    launcher: &Entity<Launcher>,
    on: bool,
    cx: &mut VisualTestContext,
) {
    launcher.update(cx, |_, cx| {
        let settings = lifecycle::services(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set::<torchsnap_base::settings::keys::ConfirmDestructive>(on, cx);
        });
    });
}

/// A launcher on `=` showing the books, painted and past any dwell, with
/// confirmations turned on.
pub(super) fn on_trash<'a>(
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

pub(super) fn waiting(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, _| launcher.confirm.is_some())
}

// =========================================================
// A long list
// =========================================================

/// The letters `l0` to `l9999` in a list keyed `letters`, of which the
/// tree holds `start..start + count`, each pasting itself.
pub(super) fn letters_tree(start: u32, count: u32) -> (Arc<ViewTree>, bool) {
    (checked(letters_list(start, count)), true)
}

/// The list of [`letters_tree`] before the host takes it.
pub(super) fn letters_list(start: u32, count: u32) -> Tree {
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

/// A launcher on `=` with the first 50 letters held, laid out.
pub(super) fn on_letters<'a>(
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
pub(super) fn selected_index(
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> Option<u32> {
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
pub(super) fn visible(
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
pub(super) fn arrow_down_to(index: u32, launcher: &Entity<Launcher>, cx: &mut VisualTestContext) {
    while selected_index(launcher, cx).is_some_and(|at| at < index) {
        press(cx, "down");
        settle(cx);
    }
    assert_eq!(selected_index(launcher, cx), Some(index));
}

// =========================================================
// A grid
// =========================================================

/// A grid keyed `emoji` of `count` square cells of 60 points or more,
/// `e0` and on, each copying itself.
pub(super) fn grid_tree(count: usize) -> (Arc<ViewTree>, bool) {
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
pub(super) fn on_grid<'a>(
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

// =========================================================
// Focus and the keys that follow it
// =========================================================

pub(super) fn field_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.input.focus_handle(cx).is_focused(window)
    })
}

/// Whether the confirmation's buttons have the focus with the one that
/// answers `answer` selected.
pub(super) fn answer_focused(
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

pub(super) fn action_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    answer_focused(
        launcher,
        crate::windows::launcher::confirm::Answer::Confirm,
        cx,
    )
}

pub(super) fn cancel_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    answer_focused(
        launcher,
        crate::windows::launcher::confirm::Answer::Cancel,
        cx,
    )
}

/// Presses `key` and draws the frames a focus move asks for.
pub(super) fn press_and_draw(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// Tabs once and draws the frames the focus move asks for.
pub(super) fn tab(cx: &mut VisualTestContext) {
    press_and_draw(cx, "tab");
}

pub(super) fn in_content(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.content_focused(window, cx)
    })
}

/// The tab stop of the view that has the keyboard focus, by its path.
pub(super) fn focused_stop(
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> Option<String> {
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

/// Presses and releases `key`, as the platform reports a key press. GPUI
/// turns Return and Space into a focused button's click on the release;
/// `simulate_keystrokes` sends only the press.
pub(super) fn press_and_release(cx: &mut VisualTestContext, key: &str) {
    let keystroke = torchsnap_ui::keys::parse_keystroke(key).expect("the test names a valid key");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
}

// =========================================================
// Stops, the focus and the pointer
// =========================================================

/// `child` in a `div` that takes the height its parent leaves, so a list
/// inside scrolls in it.
pub(super) fn pane(child: Tree) -> Tree {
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

/// A button keyed and labelled `key` that runs `run <key>`.
pub(super) fn tool(key: &str) -> Tree {
    button(Button::new(
        key,
        Line::sanitized(key),
        Actions::new().primary("Run", format!("run {key}")),
    ))
}

/// The key the stop at the renderer's `path` has selected.
pub(super) fn selected_in(
    launcher: &Entity<Launcher>,
    path: &str,
    cx: &mut VisualTestContext,
) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        let keyboard = &launcher.view.as_ref()?.keyboard.keyboard;
        keyboard.current(keyboard.stop_at(path)?)?.key
    })
}

/// A gadget's kit dialog that asks before a note is deleted: Delete sends
/// `delete`, and with `cancel` a button labelled so sends `keep`.
pub(super) fn delete_note_dialog(cancel: Option<&str>) -> Tree {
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

// =========================================================
// Markdown links
// =========================================================

/// A heading's link, 0, and a link at the start of a paragraph, 1.
pub(super) const LINKS: &str =
    "# [Top](https://example.com/top)\n\n[next](https://example.com/n) after";

/// A row keyed `result` titled `result` with a Copy action, above the
/// markdown of [`LINKS`] in a `div` keyed `notes`.
pub(super) fn link_view(result: &str) -> Arc<ViewTree> {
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

/// The launcher on the link view, its first tree painted.
pub(super) fn on_link_view(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    paint_link_view(&port, &launcher, cx);
    (port, launcher, cx)
}

/// Opens the link view on `launcher` over `port` and paints its first
/// tree.
pub(super) fn paint_link_view(
    port: &ViewPort,
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) {
    type_query(launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(link_view("4")), None, None, 0));
    settle(cx);
}

// =========================================================
// Tab through a view's links
// =========================================================

pub(super) fn footer_primary(
    launcher: &Entity<Launcher>,
    cx: &mut VisualTestContext,
) -> Option<String> {
    launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher
            .view_footer(in_content, Some(window), cx)
            .primary
            .map(|hint| hint.label)
    })
}

// =========================================================
// A view's overlay
// =========================================================

/// A list keyed `notes` of `n0` to `n4` in a pane, with `over` after it.
pub(super) fn notes_under(over: Option<Tree>) -> Arc<ViewTree> {
    let rows = (0..5)
        .map(|n| opening_row(&format!("n{n}"), false))
        .collect();
    let mut children = vec![pane(rows_list("notes", rows))];
    children.extend(over);
    checked(column(children))
}

// =========================================================
// Held keys
// =========================================================

/// `key` staying down after its press: the platform repeats it `count`
/// times with `is_held` set, then it comes up.
pub(super) fn repeat_and_release(cx: &mut VisualTestContext, key: &str, count: usize) {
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

// =========================================================
// Ctrl+D and Ctrl+U scroll a long detail from the field
// =========================================================

/// A list keyed `notes` of 30 notes, each keyed and titled by its name,
/// beside `detail`.
pub(super) fn notes_with_detail(detail: Tree) -> Arc<ViewTree> {
    checked(notes_beside(detail))
}

/// The tree of [`notes_with_detail`] before the host takes it.
pub(super) fn notes_beside(detail: Tree) -> Tree {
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
pub(super) fn detail_of_lines(lines: usize) -> Arc<ViewTree> {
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
pub(super) fn on_list_with_detail(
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

pub(super) fn has_scroll_hint(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .view_footer(false, None, cx)
            .hints
            .iter()
            .any(|hint| hint.label == "Scroll" && hint.also.is_some())
    })
}

// =========================================================
// The view's height: its content's, at most the area (ADR 49)
// =========================================================

/// The greatest height of the view's area: a full page of result rows.
pub(super) const FULL_AREA: f32 =
    crate::windows::launcher::results::PAGE_SIZE as f32 * crate::components::ResultRow::HEIGHT;

pub(super) fn area_height(cx: &mut VisualTestContext) -> f32 {
    f32::from(
        cx.debug_bounds("view-area")
            .expect("the view is drawn")
            .size
            .height,
    )
}

// =========================================================
// What assistive technology hears
// =========================================================

pub(super) fn active(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .input
            .read(cx)
            .exposed_active_option()
            .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
    })
}

// =========================================================
// A selected entry's query preview
// =========================================================

pub(super) fn escape_hint(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| launcher.escape_hint(false, None, cx))
}
