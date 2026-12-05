// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher: which text opens, feeds and closes a
//! session, when the view shows as busy, and what the launcher shows when
//! the host refuses a tree or the session ends.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use torchsnap_core::error::SharedError;
use torchsnap_core::gadgets::UserStamp;
use torchsnap_gadget_ui::Icon;
use torchsnap_gadget_ui::ui;
use torchsnap_gadget_ui::ui::layout::ROW_HEIGHT;
use torchsnap_ui::assets::HeroIconAssets;

use super::super::Launcher;
use super::super::session::LauncherWindow;
use super::*;
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    Action, ActionSlot, EntryIcon, IconBytes, LauncherPort, OpenRefused, PostAction, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry, UpdateEntry, ViewSink, ViewWindow,
};
use crate::test_support::mock_launcher::ViewCall;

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
                source: "test".into(),
                entries: self.entries.clone(),
            });
        }
        sink(SearchMessage::Done);
        SearchHandle::new(|| {})
    }

    fn execute(
        &self,
        _: &str,
        _: &str,
        _: ActionSlot,
        _: UserStamp,
    ) -> Result<PostAction, SharedError> {
        Ok(PostAction::KeepOpen)
    }

    fn execute_inline(
        &self,
        _: &str,
        _: &str,
        _: u64,
        _: ActionSlot,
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
                gadget: "emoji".into(),
                prefix: prefix.clone(),
            };
        }
        self.routes
            .iter()
            .filter(|(prefix, _, _)| query.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _, _)| prefix.len())
            .map_or(Route::Plain, |(prefix, gadget, view)| Route::View {
                gadget: gadget.clone(),
                view: view.clone(),
                prefix: prefix.clone(),
            })
    }

    fn view_prefix(&self, gadget: &str, view: &str) -> Option<String> {
        self.declared
            .iter()
            .find(|(owner, name, _)| owner == gadget && name == view)
            .map(|(_, _, prefix)| prefix.clone())
    }

    fn open_view(
        &self,
        request: OpenViewRequest,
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
            gadget: request.gadget.clone(),
            id: state.next_id,
        };
        let id = state.next_id;
        state.live.push(id);
        state.calls.push(ViewCall::Open(request));
        state.sinks.insert(session.id, sink);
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
        slot: ActionSlot,
        activation: crate::views::activation::UserActivation,
    ) -> bool {
        let mut state = self.state();
        if state
            .painted
            .get(&session.id)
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
        state.painted.insert(session.id, version);
        state
            .calls
            .push(ViewCall::Painted(session.clone(), version));
    }

    fn open_view_link(
        &self,
        session: &ViewSession,
        version: u64,
        path: &str,
        _activation: crate::views::activation::UserActivation,
    ) -> bool {
        self.state().calls.push(ViewCall::OpenLink {
            session: session.clone(),
            version,
            path: path.to_owned(),
        });
        true
    }

    fn collection_window(&self, session: &ViewSession, window: ViewWindow) {
        self.state()
            .calls
            .push(ViewCall::Window(session.clone(), window));
    }

    fn close(&self, session: &ViewSession) {
        let mut state = self.state();
        state.live.retain(|id| *id != session.id);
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
        cx.bind_keys(crate::keymap::all_bindings());
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::super::tests::test_settings(cx);
        cx.set_global(
            LauncherWindow::new(
                port,
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            )
            .on_test_executor(),
        );
    });
    cx.add_window_view(Launcher::new)
}

fn type_query(launcher: &Entity<Launcher>, text: &str, cx: &mut VisualTestContext) {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query(text, window, cx)
    });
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
        gadget: "calculator".into(),
        id,
    }
}

/// A list of `notes` as the host's validator passes it.
fn tree(notes: &[&str]) -> Arc<ViewTree> {
    let notes: Vec<String> = notes.iter().map(|note| (*note).to_owned()).collect();
    let node: ui::Node<String> = ui::list("Notes")
        .items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        )
        .into();
    Arc::new(
        node.validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value,
    )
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
        session,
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
        markdown: Default::default(),
    }
}

fn opened_query(calls: &[ViewCall]) -> Vec<(String, String)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(request) => Some((request.view.clone(), request.query.clone())),
            _ => None,
        })
        .collect()
}

fn shown_keys(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref()?;
        let tree = open.shown_tree()?;
        Some(
            tree.collection()
                .expect("a list")
                .items()
                .iter()
                .filter_map(|slot| slot.item())
                .map(|item| item.key().to_owned())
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
    let ViewCall::Open(request) = &calls[0] else {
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

/// `message`, an update, with `images` and `markdown` in place of its own.
fn with_content(
    message: ViewMessage,
    images: &[(&str, &[u8])],
    markdown: &[(&str, &str)],
) -> ViewMessage {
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
                        torchsnap_gadget_ui_host::model::ImageSource::Key((*key).to_owned()),
                        Arc::<[u8]>::from(*bytes),
                    )
                })
                .collect(),
        ),
        markdown: Arc::new(
            markdown
                .iter()
                .map(|(path, source)| {
                    (
                        (*path).to_owned(),
                        Arc::new(torchsnap_markdown::parse(source)),
                    )
                })
                .collect(),
        ),
    }
}

#[gpui::test]
fn every_update_brings_the_images_and_markdown_the_view_draws_now(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_content(
            update(1, 1, Some(tree(&["milk"])), None, None, 0),
            &[("photo", &[1])],
            &[("/notes", "first")],
        ),
    );
    cx.run_until_parked();
    // Bytes can arrive with an update that brings no new tree.
    port.deliver(
        1,
        with_content(
            update(1, 1, None, None, None, 0),
            &[("photo", &[1]), ("later", &[2])],
            &[("/notes", "first")],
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
        assert_eq!(open.markdown.len(), 1);
        assert!(open.markdown.contains_key("/notes"));
    });
}

#[gpui::test]
fn a_picture_the_session_sent_is_decoded_and_drawn_in_the_view(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A cat")).key("photo"))
        .into();
    let tree = Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    );
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(image::RgbaImage::new(8, 8))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encoding to memory cannot fail");
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_content(
            update(1, 1, Some(tree), None, None, 0),
            &[("photo", &png)],
            &[],
        ),
    );
    // The first frame measures the picture's box, the next asks for its
    // decode, and the decode's end draws it.
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    assert!(cx.debug_bounds("view-image-picture:/photo").is_some());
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
            session: 1,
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
fn an_ended_session_says_what_happened_unless_the_user_did_it() {
    assert_eq!(
        end_line(EndReason::Crashed, "Calculator", false).as_deref(),
        Some("Calculator: stopped working")
    );
    assert_eq!(
        end_line(EndReason::Crashed, "Calculator", true),
        None,
        "the notice says it"
    );
    assert_eq!(end_line(EndReason::Disabled, "Calculator", false), None);
    assert_eq!(
        end_line(EndReason::Failed, "Calculator", false).as_deref(),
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
            session: 1,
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
            session: 1,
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
// Stops, the footer and the selection's rest (A10, A11, A15, A16)
// =========================================================

/// An inline over a matcher list of `fruit`, whose items copy themselves.
fn calc_tree(fruit: &[&str], subscribes: bool) -> (Arc<ViewTree>, bool) {
    let fruit: Vec<String> = fruit.iter().map(|name| (*name).to_owned()).collect();
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", "4", ui::text("4")).primary("Copy", "copy result".to_owned()))
        .child(
            ui::list("Fruit")
                .items(
                    &fruit,
                    |name| name.as_str(),
                    |name| {
                        ui::item(name.as_str(), name.as_str())
                            .primary("Paste", format!("paste {name}"))
                    },
                )
                .filter_matcher(),
        )
        .into();
    let tree = node
        .validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value;
    (Arc::new(tree), subscribes)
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
        images: Default::default(),
        markdown: Default::default(),
    }
}

fn selected(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<StopKey> {
    launcher.read_with(cx, |launcher, _| launcher.view.as_ref()?.selected.clone())
}

fn item_stop(key: &str) -> StopKey {
    StopKey::Item(key.to_owned())
}

fn inline_stop() -> StopKey {
    StopKey::Inline("result".into())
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
    cx.run_until_parked();
    port.calls();
    (launcher, cx)
}

#[gpui::test]
fn the_selection_starts_on_the_inline_moves_through_the_items_and_resets_per_query(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(&launcher, cx), Some(item_stop("apple")));
    cx.simulate_keystrokes("down");
    cx.simulate_keystrokes("up");
    cx.simulate_keystrokes("up");
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));

    cx.simulate_keystrokes("down");
    type_query(&launcher, "=a", cx);
    assert_eq!(selected(&launcher, cx), Some(inline_stop()), "a new query");
}

#[gpui::test]
fn the_selection_follows_its_key_across_trees_and_a_gone_key_clamps_by_place(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down down");
    assert_eq!(selected(&launcher, cx), Some(item_stop("banana")));

    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["avocado", "apple", "banana"], false), 0),
    );
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("banana")),
        "same key"
    );

    port.deliver(1, tree_update(1, 3, calc_tree(&["kiwi", "lime"], false), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("lime")),
        "the third stop is gone: the last one"
    );
}

#[gpui::test]
fn typing_filters_a_matcher_list_before_the_view_answers(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);

    type_query(&launcher, "=ban", cx);
    let stops = launcher.update(cx, |launcher, _| {
        launcher.view.as_mut().map(|open| open.stops().0.to_vec())
    });
    assert_eq!(stops, Some(vec![inline_stop(), item_stop("banana")]));

    type_query(&launcher, "=zzz", cx);
    let stops = launcher.update(cx, |launcher, _| {
        launcher.view.as_mut().map(|open| open.stops().0.to_vec())
    });
    assert_eq!(
        stops,
        Some(vec![inline_stop(), StopKey::Empty]),
        "No matches"
    );
}

#[gpui::test]
fn the_footer_shows_the_slots_of_the_selected_stop(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    let primary = |launcher: &Entity<Launcher>, cx: &mut VisualTestContext| {
        launcher.read_with(cx, |launcher, _| {
            launcher
                .view
                .as_ref()
                .and_then(|open| open.footer_state().primary)
                .map(|hint| hint.label)
        })
    };
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Copy"));
    cx.simulate_keystrokes("down");
    assert_eq!(primary(&launcher, cx).as_deref(), Some("Paste"));
}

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
            ViewInput::Selected(key) => Some((key, stamp)),
            ViewInput::Query(_) => None,
        })
        .collect()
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
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the first subscribed tree hears where the selection is"
    );

    cx.simulate_keystrokes("down");
    cx.executor()
        .advance_clock(SELECTION_REST - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(selections(&port).is_empty(), "not before the rest");
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_REST);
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
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
    port.deliver(1, tree_update(1, 3, calc_tree(&["apple"], true), 0));
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(selections(&port), [(Some("apple".to_owned()), None)]);
}

#[gpui::test]
fn a_view_that_does_not_subscribe_hears_no_selection(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("down");
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert!(selections(&port).is_empty());
    drop(launcher);
}

#[gpui::test]
fn typing_that_filters_the_selected_item_away_tells_a_subscribed_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    selections(&port);
    cx.simulate_keystrokes("down down");
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(selections(&port)[0].0.as_deref(), Some("banana"));

    type_query(&launcher, "=ch", cx);
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(
        selections(&port),
        [(Some("result".to_owned()), None)],
        "the new query put the selection back on the inline"
    );
}

// =========================================================
// Escape and the view stack (A18 to A24)
// =========================================================

use super::super::escape::{Activation, EscapeOutcome};
use super::super::view_stack::{MAX_STACK, OpenOrigin, RequestedView, StackLevel};
use torchsnap_core::settings::keys::{EscapeMode, LauncherEscape};

fn field(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.input.read(cx).text().to_string()
    })
}

fn outcome(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> EscapeOutcome {
    launcher.read_with(cx, |launcher, cx| launcher.escape_outcome(false, cx))
}

fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
}

fn set_escape_mode(launcher: &Entity<Launcher>, mode: EscapeMode, cx: &mut VisualTestContext) {
    launcher.update(cx, |_, cx| {
        let settings = session::session(cx).settings.clone();
        settings.update(cx, |settings, cx| settings.set::<LauncherEscape>(mode, cx));
    });
}

fn rows(titles: &[&str]) -> Vec<SourcedEntry> {
    titles
        .iter()
        .enumerate()
        .map(|(index, title)| SourcedEntry {
            source: "test".into(),
            id: (*title).into(),
            title: (*title).into(),
            subtitle: None,
            icon: None,
            score: 1000 - index as u32,
            title_positions: Vec::new(),
            subtitle_positions: Vec::new(),
            actions: vec![Action::unlabeled(ActionSlot::Primary)],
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
        gadget: "calculator".into(),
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

fn opened(calls: &[ViewCall]) -> Vec<OpenViewRequest> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::Open(request) => Some(request.clone()),
            _ => None,
        })
        .collect()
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
            session: 1,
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
            session: 2,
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
        launcher.read_with(cx, |launcher, cx| launcher.escape_hint(false, cx))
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
    assert_eq!(selected.as_deref(), Some("gamma"), "the third row again");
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
        reopened[0].remembered.as_deref(),
        Some("banana"),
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
    assert_eq!(selected(&launcher, cx), Some(item_stop("banana")));
    assert_eq!(
        outcome(&launcher, cx),
        EscapeOutcome::ClearQuery,
        "the typed prefix view at the bottom keeps its Escape"
    );
}

#[gpui::test]
fn a_remembered_item_the_rebuilt_view_no_longer_has_leaves_the_inline_selected(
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
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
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
            .is_some_and(|open| open.remembered == Some(item_stop("banana")))
    }));
    (port, launcher, cx)
}

#[gpui::test]
fn the_first_tree_of_a_rebuild_without_the_remembered_stop_takes_enter_at_once(
    cx: &mut TestAppContext,
) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);
    let mut rebuilt = tree_update(3, 1, calc_tree(&["apple"], false), 0);
    if let ViewMessage::Update { entry, .. } = &mut rebuilt {
        *entry = UpdateEntry::Rebuild;
    }
    port.deliver(3, rebuilt);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn typing_during_a_rebuild_overrides_the_remembered_stop(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    // The matcher keeps banana for this query.
    type_query(&launcher, "=an", cx);
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
}

#[gpui::test]
fn a_move_during_a_rebuild_overrides_the_remembered_stop(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    press(cx, "down");
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
}

#[gpui::test]
fn a_hover_during_a_rebuild_overrides_the_remembered_stop(cx: &mut TestAppContext) {
    let (port, launcher, cx) = rebuilding_with_banana_remembered(cx);

    launcher.update(cx, |launcher, cx| {
        launcher.hover_view_stop(SurfaceStop::Item(0), cx);
    });
    port.deliver(
        3,
        tree_update(3, 1, calc_tree(&["apple", "banana"], false), 0),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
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
            session: 3,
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
            session: 2,
            reason: EndReason::Crashed,
        },
    );
    cx.run_until_parked();

    launcher.read_with(cx, |launcher, _| {
        assert!(launcher.view.is_none());
        assert!(launcher.stack.is_empty());
        assert_eq!(
            launcher.footer_text().as_deref(),
            Some("calculator: stopped working")
        );
    });
    assert_eq!(field(&launcher, cx), "a");
    assert_eq!(port.searches(), ["a"]);
}

// =========================================================
// Running a view's actions and the dwell (A28, A41)
// =========================================================

use super::super::{CHANGE_DWELL, CHANGED_NOTICE};
use super::gadget_view::SurfaceStop;

/// An inline titled `result` over `fruit`, each with a Paste action and
/// `cherry` also with a delete action.
fn fruit_view(result: &str, fruit: &[&str]) -> Arc<ViewTree> {
    let fruit: Vec<String> = fruit.iter().map(|name| (*name).to_owned()).collect();
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", result, ui::text(result)).primary("Copy", "copy".to_owned()))
        .child(ui::list("Fruit").items(
            &fruit,
            |name| name.as_str(),
            |name| {
                let item = ui::item(name.as_str(), name.as_str())
                    .primary("Paste", format!("paste {name}"));
                if name == "cherry" {
                    item.delete(format!("delete {name}"))
                } else {
                    item
                }
            },
        ))
        .into();
    Arc::new(
        node.validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value,
    )
}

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
        session,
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
        markdown: Default::default(),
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

fn activations(calls: &[ViewCall]) -> Vec<(u64, String, ActionSlot)> {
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

fn path_of(tree: &ViewTree, stop: &StopKey, slot: ActionSlot) -> String {
    view_stops::stop_action(stop, tree, slot)
        .expect("the stop fills the slot")
        .path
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
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DWELL);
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
    cx.run_until_parked();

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
fn enter_runs_the_selected_stops_enter_action_of_the_painted_tree(cx: &mut TestAppContext) {
    let port = calc();
    let (_launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let tree = fruit_view("4", &["apple", "cherry"]);

    press(cx, "enter");
    press(cx, "down enter");

    assert_eq!(
        activations(&port.calls()),
        [
            (
                1,
                path_of(&tree, &inline_stop(), ActionSlot::Primary),
                ActionSlot::Primary
            ),
            (
                1,
                path_of(&tree, &item_stop("apple"), ActionSlot::Primary),
                ActionSlot::Primary
            ),
        ]
    );
}

#[gpui::test]
fn a_slot_key_runs_the_stops_slot_and_falls_through_when_the_stop_lacks_it(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let tree = fruit_view("4", &["apple", "cherry"]);

    press(cx, "down down cmd-backspace");
    assert_eq!(
        activations(&port.calls()),
        [(
            1,
            path_of(&tree, &item_stop("cherry"), ActionSlot::Delete),
            ActionSlot::Delete
        )]
    );
    assert_eq!(field(&launcher, cx), "=", "the key did not reach the field");

    type_query(&launcher, "=2", cx);
    port.calls();
    // The inline fills no delete slot: the key deletes the field's text.
    press(cx, "cmd-backspace");
    assert!(activations(&port.calls()).is_empty());
    assert_eq!(field(&launcher, cx), "");
}

/// A list the gadget filters itself, without an inline, that names
/// `initial`; empty, it offers an action on its empty state.
fn picked_list(fruit: &[&str], initial: Option<&str>) -> Arc<ViewTree> {
    let fruit: Vec<String> = fruit.iter().map(|name| (*name).to_owned()).collect();
    let mut list = ui::list("Fruit")
        .items(
            &fruit,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()).primary("Paste", format!("paste {name}")),
        )
        .empty(ui::empty("No fruit").action("Plant", "plant".to_owned()));
    if let Some(initial) = initial {
        list = list.initial(initial);
    }
    let node: ui::Node<String> = list.into();
    Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    )
}

/// The `=` view showing `first`, then the user typing `2`, answered by
/// `answer`.
fn typed_over(
    first: Arc<ViewTree>,
    answer: Arc<ViewTree>,
    cx: &mut TestAppContext,
) -> (Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(first), None, None, 0));
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    let covered = port.state().next_seq;
    port.deliver(1, update(1, 2, Some(answer), None, None, covered));
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn the_tree_answering_a_new_query_selects_its_initial_item_over_the_old_key(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = typed_over(
        picked_list(&["apple", "banana", "cherry"], None),
        picked_list(&["apple", "cherry"], Some("cherry")),
        cx,
    );

    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
}

#[gpui::test]
fn the_tree_answering_a_new_query_after_an_empty_one_selects_its_initial_item(
    cx: &mut TestAppContext,
) {
    let (launcher, cx) = typed_over(
        picked_list(&[], None),
        picked_list(&["apple", "banana", "cherry"], Some("banana")),
        cx,
    );

    assert_eq!(selected(&launcher, cx), Some(item_stop("banana")));
}

#[gpui::test]
fn a_move_before_the_answer_keeps_the_users_stop(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"], None)),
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
            Some(picked_list(&["apple", "banana", "cherry"], Some("cherry"))),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(item_stop("banana")));
}

#[gpui::test]
fn a_hover_before_the_answer_keeps_the_hovered_stop(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(picked_list(&["apple", "banana", "cherry"], None)),
            None,
            None,
            0,
        ),
    );
    cx.run_until_parked();
    type_query(&launcher, "=2", cx);
    launcher.update(cx, |launcher, cx| {
        launcher.hover_view_stop(SurfaceStop::Item(1), cx);
    });
    let covered = port.state().next_seq;

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["apple", "banana", "cherry"], Some("cherry"))),
            None,
            None,
            covered,
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(item_stop("banana")));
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
            Some(picked_list(&["apple", "banana", "cherry"], None)),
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

    port.deliver(
        1,
        update(
            1,
            2,
            Some(picked_list(&["apple", "banana"], Some("banana"))),
            None,
            None,
            older,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(item_stop("apple")));

    port.deliver(
        1,
        update(
            1,
            3,
            Some(picked_list(&["apple", "cherry"], Some("cherry"))),
            None,
            None,
            newest,
        ),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
}

#[gpui::test]
fn a_click_on_a_stop_selects_it_and_runs_its_enter_action(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    let tree = fruit_view("4", &["apple", "cherry"]);
    let before = latest(&launcher, cx);

    launcher.update(cx, |launcher, cx| {
        launcher.click_view_stop(SurfaceStop::Item(1), cx);
    });
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
    assert_eq!(
        activations(&port.calls()),
        [(
            1,
            path_of(&tree, &item_stop("cherry"), ActionSlot::Primary),
            ActionSlot::Primary
        )]
    );
    assert!(
        latest(&launcher, cx) > before,
        "the click is an interaction"
    );
}

#[gpui::test]
fn a_click_on_an_unselected_stop_runs_with_the_latest_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit_view(&port, &["apple", "cherry"], cx);
    port.state().activation_stamps.clear();

    launcher.update(cx, |launcher, cx| {
        launcher.click_view_stop(SurfaceStop::Item(1), cx);
    });
    cx.run_until_parked();

    let latest = latest(&launcher, cx);
    assert_eq!(port.state().activation_stamps, [latest]);
}

#[gpui::test]
fn a_resting_selection_reaches_the_view_before_the_action(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, true, cx);
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DWELL);
    port.calls();

    press(cx, "down enter");

    let calls = port.calls();
    let selected_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Send(_, ViewInput::Selected(Some(key))) if key == "apple"))
        .expect("the selection went out");
    let activated_at = calls
        .iter()
        .position(|call| matches!(call, ViewCall::Activate { .. }))
        .expect("the action ran");
    assert!(selected_at < activated_at, "{calls:?}");
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert!(
        !port
            .calls()
            .iter()
            .any(|call| matches!(call, ViewCall::Send(..))),
        "the rest sends nothing more"
    );
    drop(launcher);
}

#[gpui::test]
fn a_changed_stop_holds_enter_for_the_dwell_then_runs(cx: &mut TestAppContext) {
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
        .advance_clock(CHANGE_DWELL - Duration::from_millis(1));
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
        "the changed stop holds Enter for the dwell"
    );
}

#[gpui::test]
fn a_changed_stop_holds_enter_through_a_later_tree_that_leaves_it_as_it_is(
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
    // The inline the selection rests on reads as in the tree before.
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
        .advance_clock(CHANGE_DWELL - Duration::from_millis(101));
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
    cx.executor().advance_clock(CHANGE_DWELL);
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
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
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
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
    port.calls();

    press(cx, "enter");
    assert_eq!(activations(&port.calls()).len(), 1);
}

#[gpui::test]
fn a_tree_answering_the_users_move_that_changes_the_stop_runs_at_once(cx: &mut TestAppContext) {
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
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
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
    let tree = fruit_view("5", &["apple", "cherry"]);
    assert_eq!(
        activations(&port.calls()),
        [(
            2,
            path_of(&tree, &item_stop("cherry"), ActionSlot::Primary),
            ActionSlot::Primary
        )]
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
fn enter_after_a_rebuild_lost_the_remembered_stop_is_held(cx: &mut TestAppContext) {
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
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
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
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));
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
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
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
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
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
            session: 1,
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
        cx.bind_keys(crate::keymap::all_bindings());
        let launcher_session = cx.new(|_| LauncherSession::default());
        let settings = super::super::tests::test_settings(cx);
        cx.set_global(
            LauncherWindow::new(
                port.clone(),
                Arc::new(HeroIconAssets::new()),
                launcher_session,
                settings,
            )
            .on_test_executor(),
        );
        registry::register::<Launcher>(cx);
        registry::open(OpenRequest::Launcher, cx).expect("the launcher opens");
    });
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
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    cx.update(session::hide);
    window.run_until_parked();
    port.calls();

    cx.update(|cx| {
        super::super::show_with_view(
            "calculator".into(),
            torchsnap_gadget_ui::ViewRequest::named("entry")
                .argument("h7")
                .query("2"),
            cx,
        );
    });
    window.run_until_parked();

    assert!(cx.update(|cx| session::is_visible(cx)));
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
            "calculator".into(),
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

#[gpui::test]
fn a_dismiss_closes_the_views_session_at_once_and_draws_the_view_until_the_window_is_gone(
    cx: &mut TestAppContext,
) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.deliver(1, update(1, 1, Some(tree(&["4"])), None, None, 1));
    window.run_until_parked();
    port.calls();

    cx.update(session::dismiss);
    window.run_until_parked();

    let calls = port.calls();
    assert!(
        calls.contains(&ViewCall::Close(session(1))),
        "the host hears the close before the fade ends: {calls:?}"
    );
    assert!(
        !calls
            .iter()
            .any(|call| matches!(call, ViewCall::Painted(..) | ViewCall::Send(..))),
        "a closed session hears nothing more: {calls:?}"
    );
    assert!(
        window.debug_bounds("view-area").is_some(),
        "the fading window still shows the view"
    );

    // A late message of the closed session changes nothing on screen.
    port.deliver(1, update(1, 2, Some(tree(&["5"])), None, None, 1));
    window.run_until_parked();
    assert!(port.calls().is_empty());
}

#[gpui::test]
fn a_dismissed_view_opens_again_on_the_next_show(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    cx.update(session::dismiss);
    cx.executor()
        .advance_clock(super::super::window::FADE_OUT * 2);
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
        .advance_clock(super::super::window::FADE_OUT * 2);
    cx.run_until_parked();
    assert!(port.calls().contains(&ViewCall::Close(session(1))));
    cx.update(session::show);
    cx.run_until_parked();

    assert_eq!(opened_query(&port.calls()), [("calc".into(), "2".into())]);
}

#[gpui::test]
fn a_view_hidden_and_shown_within_the_fade_opens_again_with_the_kept_query(
    cx: &mut TestAppContext,
) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(session::hide);
    window.run_until_parked();
    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    cx.update(session::show);
    window.run_until_parked();

    assert_eq!(opened_query(&port.calls()), [("calc".into(), "2".into())]);
    assert_eq!(field(&launcher, &mut window), "=2");
    assert!(launcher.read_with(&window, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.session.id == 2)
    }));
}

#[gpui::test]
fn a_dismissed_view_shown_within_the_fade_leaves_the_launcher_empty(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(session::dismiss);
    window.run_until_parked();
    cx.update(session::show);
    window.run_until_parked();

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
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

/// Books with a destructive Delete each; `subtitle` is what each row reads
/// below its title.
fn trash_view(books: &[&str], subtitle: &str) -> Arc<ViewTree> {
    let books: Vec<String> = books.iter().map(|book| (*book).to_owned()).collect();
    let node: ui::Node<String> = ui::list("Books")
        .items(
            &books,
            |book| book.as_str(),
            |book| {
                ui::item(book.as_str(), book.as_str())
                    .subtitle(subtitle)
                    .primary("Open", format!("open {book}"))
                    .delete(
                        torchsnap_gadget_ui::Action::new(format!("delete {book}")).destructive(),
                    )
            },
        )
        .into();
    Arc::new(
        node.validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value,
    )
}

fn set_confirm_destructive(launcher: &Entity<Launcher>, on: bool, cx: &mut VisualTestContext) {
    launcher.update(cx, |_, cx| {
        let settings = session::session(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set::<torchsnap_core::settings::keys::ConfirmDestructive>(on, cx);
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
    cx.run_until_parked();
    cx.executor().advance_clock(CHANGE_DWELL);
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

    let tree = trash_view(&["dune", "emma"], "paperback");
    assert_eq!(
        activations(&port.calls()),
        [(
            1,
            path_of(&tree, &item_stop("dune"), ActionSlot::Delete),
            ActionSlot::Delete
        )]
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
        cx.debug_bounds("launcher-card"),
        card,
        "hiding the card from assistive technology moved it"
    );
    assert!(action_focused(&launcher, cx));
    assert!(in_content(&launcher, cx), "the field's keys are off");
    assert_eq!(
        announced(&launcher, cx),
        None,
        "VoiceOver reads the focused button in its dialog"
    );
    assert!(
        cx.debug_bounds("modal-card").is_some(),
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
fn return_runs_the_stops_action_in_the_painted_tree_with_a_fresh_stamp(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");
    // A timer's tick sends the same stop in a newer tree.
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

    let tree = trash_view(&["dune", "emma"], "paperback");
    assert_eq!(
        activations(&port.calls()),
        [(
            2,
            path_of(&tree, &item_stop("dune"), ActionSlot::Delete),
            ActionSlot::Delete
        )],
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
        .debug_bounds("modal-scrim")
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
fn a_click_on_a_stop_while_the_confirmation_waits_runs_nothing(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    launcher.update(cx, |launcher, cx| {
        launcher.click_view_stop(SurfaceStop::Item(1), cx);
    });
    cx.run_until_parked();

    assert!(activations(&port.calls()).is_empty());
    assert!(waiting(&launcher, cx));
    assert_eq!(selected(&launcher, cx), Some(item_stop("dune")));
}

#[gpui::test]
fn while_a_confirmation_waits_the_footer_names_only_escapes_cancel(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    let footer = launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher.view_footer(in_content, cx)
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
        launcher.notice = Some("Clipboard could not start".to_owned());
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
            selected(&launcher, cx),
            Some(item_stop("dune")),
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
fn a_tree_that_takes_the_stop_away_or_changes_it_closes_the_overlay_unanswered(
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
    assert!(!waiting(&launcher, cx), "the stop went");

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
    assert!(!waiting(&launcher, cx), "the stop reads otherwise");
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
fn a_question_asked_on_the_painted_tree_ends_when_a_newer_tree_that_changes_the_stop_is_painted(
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
    cx.executor().advance_clock(CHANGE_DWELL);
    cx.run_until_parked();
    port.calls();
    // A tree that changes the stop arrives, and the click comes before the
    // frame that paints it: the question is about the painted tree's stop.
    launcher.update_in(cx, |launcher, window, cx| {
        let changed = view_update(
            1,
            2,
            Some(emptying_view("hardcover")),
            Vec::new(),
            Origin::Launcher,
        );
        launcher.apply_view_message(1, changed, window, cx);
        let painted = launcher.view.as_ref().and_then(|open| open.painted.clone());
        assert_eq!(painted.map(|(version, _)| version), Some(1), "no frame yet");
        launcher.click_view_stop(SurfaceStop::Item(0), cx);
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
        "the confirmation ran the changed stop's action"
    );
    assert!(!waiting(&launcher, cx), "the question ended unanswered");
}

/// The actions of the book that empties for good.
fn emptying_actions() -> torchsnap_gadget_ui::Actions<String> {
    let mut actions = torchsnap_gadget_ui::Actions::default();
    actions.primary =
        Some(torchsnap_gadget_ui::Action::labeled("Empty", "empty dune".to_owned()).destructive());
    actions
}

/// One book whose Enter empties it for good, under `subtitle`.
fn emptying_view(subtitle: &str) -> Arc<ViewTree> {
    let node: ui::Node<String> = ui::list("Books")
        .item(
            ui::item("dune", "dune")
                .subtitle(subtitle)
                .with_actions(emptying_actions()),
        )
        .into();
    Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    )
}

#[gpui::test]
fn a_tick_tree_that_leaves_the_stop_unchanged_keeps_the_overlay(cx: &mut TestAppContext) {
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
fn while_the_overlay_waits_arrows_and_page_keys_leave_the_selection_and_a_new_query_ends_it(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_trash(&port, cx);
    press(cx, "cmd-backspace");

    for key in ["down", "pagedown", "pageup", "up"] {
        press(cx, key);
        assert_eq!(selected(&launcher, cx), Some(item_stop("dune")), "{key}");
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

use super::super::announce::VIEW_SPEECH_WINDOW;

fn active(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .input
            .read(cx)
            .exposed_active_option()
            .map(|option| format!("{} ({}/{})", option.label, option.position, option.size))
    })
}

fn spoken(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.spoken.as_ref())
            .map(|(sentence, _)| sentence.clone())
    })
}

/// A list of `notes` under `status`.
fn status_view(status: &str, notes: &[&str]) -> Arc<ViewTree> {
    let notes: Vec<String> = notes.iter().map(|note| (*note).to_owned()).collect();
    let node: ui::Node<String> = ui::vstack()
        .child(ui::status(status))
        .child(
            ui::list("Notes")
                .items(
                    &notes,
                    |note| note.as_str(),
                    |note| ui::item(note.as_str(), note.as_str()).subtitle("today"),
                )
                .filter_matcher(),
        )
        .into();
    Arc::new(
        node.validate_view_resolving(
            |message| Ok(message.clone()),
            &mut Icons::new(|icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
        )
        .expect("a valid view")
        .value,
    )
}

#[gpui::test]
fn the_field_names_the_selected_stop_with_its_place_the_inline_first(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    assert_eq!(active(&launcher, cx).as_deref(), Some("4 (1/4)"));
    press(cx, "down");
    assert_eq!(active(&launcher, cx).as_deref(), Some("apple (2/4)"));
}

#[gpui::test]
fn an_item_option_says_its_subtitle_and_no_matches_speaks_at_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(status_view("2 notes", &["milk", "eggs"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    assert_eq!(active(&launcher, cx).as_deref(), Some("milk, today (1/2)"));

    type_query(&launcher, "=zzz", cx);
    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("No matches (1/1)"),
        "the host's own words, never held back"
    );
}

#[gpui::test]
fn the_announcer_speaks_a_change_of_status_at_most_once_in_two_seconds(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        view_update(
            1,
            1,
            Some(status_view("Syncing", &["milk"])),
            Vec::new(),
            Origin::Launcher,
        ),
    );
    cx.run_until_parked();
    assert_eq!(spoken(&launcher, cx).as_deref(), Some("Syncing"));

    // The same text says nothing new.
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(status_view("Syncing", &["milk", "eggs"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    let first = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().and_then(|open| open.spoken.clone())
    });

    cx.executor().advance_clock(Duration::from_millis(500));
    port.deliver(
        1,
        view_update(
            1,
            3,
            Some(status_view("Synced", &["milk"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    port.deliver(
        1,
        view_update(
            1,
            4,
            Some(status_view("Synced 2", &["milk"])),
            Vec::new(),
            Origin::Gadget,
        ),
    );
    cx.run_until_parked();
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher
            .view
            .as_ref()
            .and_then(|open| open.spoken.clone())),
        first,
        "held back within the window"
    );

    cx.executor().advance_clock(VIEW_SPEECH_WINDOW);
    cx.run_until_parked();
    assert_eq!(
        spoken(&launcher, cx).as_deref(),
        Some("Synced 2"),
        "the newest, once"
    );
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

/// The `=` view's tree over 10 000 letters `l0` to `l9999`, holding the
/// window `start..start + count`, with `selected` as the host's selected
/// key and `initial` as the list's initial key.
fn letters_tree(
    start: u32,
    count: u32,
    selected: Option<&str>,
    initial: Option<&str>,
) -> (Arc<ViewTree>, bool) {
    let request = torchsnap_gadget_ui::window::WindowRequest {
        start,
        count,
        selected: selected.map(str::to_owned),
        ..torchsnap_gadget_ui::window::WindowRequest::default()
    };
    letters_under(request, initial)
}

/// The `=` view's tree over 10 000 letters, cut by `request`.
fn letters_under(
    request: torchsnap_gadget_ui::window::WindowRequest,
    initial: Option<&str>,
) -> (Arc<ViewTree>, bool) {
    let letters: Vec<String> = (0..10_000).map(|n| format!("l{n}")).collect();
    let tree = torchsnap_gadget_ui::window::scope(request, || {
        let list = ui::list("Letters").items(
            &letters,
            |name| name.as_str(),
            |name| ui::item(name.as_str(), name.as_str()).primary("Paste", format!("paste {name}")),
        );
        let list = match initial {
            Some(key) => list.initial(key),
            None => list,
        };
        let node: ui::Node<String> = list.into();
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value
    });
    (Arc::new(tree), true)
}

/// The windows the launcher asked for since the last look.
fn windows_asked(port: &ViewPort) -> Vec<ViewWindow> {
    port.calls()
        .into_iter()
        .filter_map(|call| match call {
            ViewCall::Window(_, window) => Some(window),
            _ => None,
        })
        .collect()
}

/// A launcher on `=` with the first 50 letters held.
fn on_letters<'a>(
    port: &Arc<ViewPort>,
    initial: Option<&str>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, letters_tree(0, 50, None, initial), 0));
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn scrolling_near_the_held_edge_asks_once_for_a_window_around_what_shows(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    assert!(
        windows_asked(&port).is_empty(),
        "the top of the list is held"
    );

    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(46.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    let asked = windows_asked(&port);
    let [window] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };
    assert!(window.visible.start >= 40, "{window:?}");
    assert!(window.start <= window.visible.start);
    assert!(window.start + window.count >= window.visible.end);
    assert_eq!(
        window.count,
        3 * window.visible.len() as u32,
        "a page on each side"
    );

    // The same visible places ask nothing again until a tree answers.
    launcher.update(cx, |launcher, cx| launcher.scroll_view(1.0, cx));
    cx.run_until_parked();
    assert!(windows_asked(&port).is_empty());
}

#[gpui::test]
fn a_place_the_tree_does_not_hold_is_selected_pending_and_binds_when_its_window_arrives(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    cx.simulate_keystrokes(
        "pagedown pagedown pagedown pagedown pagedown pagedown pagedown pagedown",
    );
    let Some(StopKey::Pending(place)) = selected(&launcher, cx) else {
        panic!("a place past the window: {:?}", selected(&launcher, cx));
    };
    assert!(place >= 50);
    port.calls();
    cx.simulate_keystrokes("enter");
    assert!(
        !port
            .calls()
            .iter()
            .any(|call| matches!(call, ViewCall::Activate { .. })),
        "a place not held runs nothing"
    );

    port.deliver(1, tree_update(1, 2, letters_tree(40, 50, None, None), 0));
    cx.run_until_parked();
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop(&format!("l{place}"))),
        "the window holds the place now"
    );
}

#[gpui::test]
fn a_window_that_no_longer_holds_the_selected_item_keeps_it_selected_and_tells_nothing(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    cx.simulate_keystrokes("down down down down down");
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(item_stop("l5")));
    port.calls();

    port.deliver(
        1,
        tree_update(1, 2, letters_tree(100, 50, Some("l5"), None), 0),
    );
    cx.run_until_parked();
    cx.executor().advance_clock(SELECTION_REST);
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(item_stop("l5")));
    assert!(
        selections(&port).is_empty(),
        "a window move tells the view nothing"
    );

    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("Loading (6/10000)"),
        "the item outside the window keeps an option at its place"
    );

    cx.simulate_keystrokes("down");
    assert_eq!(
        selected(&launcher, cx),
        Some(StopKey::Pending(6)),
        "the arrow moves from the item's place"
    );
}

#[gpui::test]
fn a_selected_place_not_held_draws_the_selection_on_its_stand_in(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    cx.simulate_keystrokes(
        "pagedown pagedown pagedown pagedown pagedown pagedown pagedown pagedown",
    );
    assert!(matches!(selected(&launcher, cx), Some(StopKey::Pending(_))));

    assert!(
        cx.debug_bounds("view-selected-place").is_some(),
        "before the stand-ins are due"
    );
    cx.executor().advance_clock(STAND_IN_AFTER);
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("view-selected-place").is_some(),
        "on the stand-in"
    );
}

#[gpui::test]
fn the_initial_index_selects_a_place_not_held_and_asks_a_window_around_it(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, Some("l3000"), cx);
    assert_eq!(selected(&launcher, cx), Some(StopKey::Pending(3_000)));
    let asked = windows_asked(&port);
    assert!(
        asked
            .iter()
            .any(|window| window.start <= 3_000 && 3_000 < window.start + window.count),
        "a window around the initial place: {asked:?}"
    );
    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("Loading (3001/10000)"),
        "a place not held is spoken by its place in the whole list"
    );

    port.deliver(
        1,
        tree_update(1, 2, letters_tree(2_990, 50, None, Some("l3000")), 0),
    );
    cx.run_until_parked();
    assert_eq!(selected(&launcher, cx), Some(item_stop("l3000")));
    assert_eq!(active(&launcher, cx).as_deref(), Some("l3000 (3001/10000)"));
}

#[gpui::test]
fn a_tree_of_an_older_query_asks_for_no_window(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    type_query(&launcher, "=l7", cx);
    port.calls();
    // The tree answers the query before "l7".
    port.deliver(1, tree_update(1, 2, letters_tree(5_000, 50, None, None), 0));
    cx.run_until_parked();
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(5_000.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    assert!(windows_asked(&port).is_empty());
}

// =========================================================
// Stand-ins of the places not held (A4)
// =========================================================

/// Whether the place a selector `view-stand-in-<index>` names draws its
/// stand-in.
fn stand_in_drawn(selector: &'static str, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// A launcher on the letters, scrolled to place 5 000, which the tree does
/// not hold.
fn far_in_the_letters<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = on_letters(port, None, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(5_000.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn a_place_not_held_draws_its_stand_in_after_120_ms_until_its_window_arrives(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (_launcher, cx) = far_in_the_letters(&port, cx);
    assert!(
        !stand_in_drawn("view-stand-in-5002", cx),
        "nothing drawn at once"
    );

    cx.executor()
        .advance_clock(STAND_IN_AFTER - Duration::from_millis(1));
    cx.run_until_parked();
    assert!(
        !stand_in_drawn("view-stand-in-5002", cx),
        "nothing drawn at 119 ms"
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert!(
        stand_in_drawn("view-stand-in-5002", cx),
        "the stand-in at 120 ms"
    );

    port.deliver(1, tree_update(1, 2, letters_tree(4_990, 50, None, None), 0));
    cx.run_until_parked();
    assert!(
        !stand_in_drawn("view-stand-in-5002", cx),
        "the item in its place"
    );
}

#[gpui::test]
fn a_window_that_arrives_within_120_ms_draws_no_stand_in_first(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = far_in_the_letters(&port, cx);
    cx.executor()
        .advance_clock(STAND_IN_AFTER - Duration::from_millis(1));
    cx.run_until_parked();
    port.deliver(1, tree_update(1, 2, letters_tree(4_990, 50, None, None), 0));
    cx.run_until_parked();

    cx.executor().advance_clock(STAND_IN_AFTER);
    cx.run_until_parked();
    assert!(!stand_in_drawn("view-stand-in-5002", cx));

    // Places further down wait their own 120 ms, not what is left of
    // those before.
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(100.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    assert!(!stand_in_drawn("view-stand-in-5102", cx));
    cx.executor().advance_clock(STAND_IN_AFTER);
    cx.run_until_parked();
    assert!(stand_in_drawn("view-stand-in-5102", cx));
}

#[gpui::test]
fn an_item_without_a_title_is_spoken_untitled(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let names: Vec<String> = vec!["blank".to_owned(), "banana".to_owned()];
    let node: ui::Node<String> = ui::list("Fruit")
        .items(
            &names,
            |name| name.as_str(),
            |name| {
                let title = if name == "blank" { "" } else { name.as_str() };
                ui::item(name.as_str(), title).primary("Paste", format!("paste {name}"))
            },
        )
        .into();
    let tree = node
        .validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
        .expect("a valid view")
        .value;
    port.deliver(1, tree_update(1, 1, (Arc::new(tree), true), 0));
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(item_stop("blank")));
    assert_eq!(active(&launcher, cx).as_deref(), Some("Untitled (1/2)"));
}

// =========================================================
// A grid (A5)
// =========================================================

use super::super::actions::GRID_COLUMNS;

/// A grid of `count` small square cells, `e0` and on, under an inline
/// when `inline` is set. The launcher's list fits ten such columns.
fn grid_tree(count: usize, inline: bool) -> (Arc<ViewTree>, bool) {
    let names: Vec<String> = (0..count).map(|n| format!("e{n}")).collect();
    let grid = ui::grid("Emoji", ui::CellSize::Small, ui::Aspect::Square).items(
        &names,
        |name| name.as_str(),
        |name| ui::item(name.as_str(), name.as_str()).primary("Copy", format!("copy {name}")),
    );
    let node: ui::Node<String> = if inline {
        ui::vstack()
            .child(
                ui::inline("result", "4", ui::text("4")).primary("Copy", "copy result".to_owned()),
            )
            .child(grid)
            .into()
    } else {
        grid.into()
    };
    let tree = node
        .validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
        .expect("a valid view")
        .value;
    (Arc::new(tree), true)
}

/// A launcher on `=` showing [`grid_tree`].
fn on_grid<'a>(
    port: &Arc<ViewPort>,
    count: usize,
    inline: bool,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, tree_update(1, 1, grid_tree(count, inline), 0));
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn arrows_move_through_a_grid_by_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 30, false, cx);
    assert_eq!(selected(&launcher, cx), Some(item_stop("e0")));

    cx.simulate_keystrokes("left");
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("e0")),
        "left of the first cell"
    );
    cx.simulate_keystrokes("right");
    assert_eq!(selected(&launcher, cx), Some(item_stop("e1")));
    cx.simulate_keystrokes("down");
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("e11")),
        "down keeps the column"
    );
    cx.simulate_keystrokes("left left");
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("e9")),
        "left crosses into the row above"
    );
    cx.simulate_keystrokes("up");
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("e9")),
        "up from the first row with no inline above"
    );
    cx.simulate_keystrokes("down down down");
    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("e29")),
        "down stays on the last row"
    );
}

#[gpui::test]
fn up_from_a_grids_first_row_goes_to_the_inline(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 30, true, cx);
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
    cx.simulate_keystrokes("down right right right");
    assert_eq!(selected(&launcher, cx), Some(item_stop("e3")));

    cx.simulate_keystrokes("up");

    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
}

#[gpui::test]
fn a_page_key_in_a_grid_keeps_the_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 200, false, cx);
    cx.simulate_keystrokes("right right right pagedown");

    let Some(StopKey::Item(key)) = selected(&launcher, cx) else {
        panic!("a cell is selected: {:?}", selected(&launcher, cx));
    };
    let index: usize = key[1..].parse().expect("a cell key");
    assert!(index > 3, "the page moved: {key}");
    assert_eq!(index % 10, 3, "the column stayed: {key}");
}

#[gpui::test]
fn a_grid_of_columns_takes_left_and_right_from_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 30, false, cx);
    let context = launcher.read_with(cx, |launcher, _| launcher.key_context());
    assert!(context.contains(GRID_COLUMNS));
}

#[gpui::test]
fn a_list_leaves_left_and_right_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    let context = launcher.read_with(cx, |launcher, _| launcher.key_context());
    assert!(!context.contains(GRID_COLUMNS), "a list has one column");

    cx.simulate_keystrokes("right");

    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("l0")),
        "right moved a list's selection instead of the caret"
    );
}

#[gpui::test]
fn a_cell_is_spoken_with_its_row_and_column(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 30, false, cx);
    cx.simulate_keystrokes("down right right right");

    assert_eq!(
        active(&launcher, cx).as_deref(),
        Some("e13, row 2, column 4 (14/30)")
    );
}

// =========================================================
// The wheel and the scrollbar (A6)
// =========================================================

fn view_scroll(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().map_or(0.0, |open| open.scroll)
    })
}

/// Turns the wheel over the view's room by `delta`.
fn wheel(delta: gpui::ScrollDelta, cx: &mut VisualTestContext) {
    let room = cx.debug_bounds("view-area").expect("the room is drawn");
    cx.simulate_event(gpui::ScrollEvent {
        position: room.center(),
        delta,
        modifiers: gpui::Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_wheel_line_is_one_row_of_the_shown_list(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);

    wheel(gpui::ScrollDelta::Lines(gpui::point(0.0, -2.0)), cx);

    assert_eq!(view_scroll(&launcher, cx), 2.0 * ROW_HEIGHT);
}

#[gpui::test]
fn a_wheel_line_is_one_cell_row_of_the_shown_grid(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 200, false, cx);
    let cell = launcher.update(cx, |launcher, _| {
        launcher
            .view
            .as_mut()
            .map(OpenedView::line_height)
            .expect("a view shows")
    });
    assert!(
        cell > ROW_HEIGHT,
        "a small square cell is taller than a row"
    );

    wheel(gpui::ScrollDelta::Lines(gpui::point(0.0, -1.0)), cx);

    assert_eq!(view_scroll(&launcher, cx), cell);
}

#[gpui::test]
fn a_wheel_in_pixels_scrolls_by_them_and_asks_for_the_window_once(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(44.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    windows_asked(&port);

    wheel(
        gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-30.0))),
        cx,
    );
    wheel(
        gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(-30.0))),
        cx,
    );

    assert_eq!(view_scroll(&launcher, cx), 44.0 * ROW_HEIGHT + 60.0);
    assert!(
        windows_asked(&port).len() <= 1,
        "the wheel near the held edge asked more than once"
    );
}

#[gpui::test]
fn a_tree_with_fewer_places_keeps_the_scroll_within_its_height(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(40.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();

    port.deliver(
        1,
        tree_update(1, 2, calc_tree(&["apple", "banana"], true), 0),
    );
    cx.run_until_parked();

    assert_eq!(view_scroll(&launcher, cx), 0.0, "two rows fit the room");
}

#[gpui::test]
fn a_new_query_scrolls_the_view_to_its_top(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(10.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();

    type_query(&launcher, "=l1", cx);

    assert_eq!(view_scroll(&launcher, cx), 0.0);
}

#[gpui::test]
fn a_scrollbar_drag_scrolls_the_view_and_asks_for_the_window_there(cx: &mut TestAppContext) {
    use torchsnap_ui::scroll::source::ScrollSource as _;
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    windows_asked(&port);
    let scrollbar = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .map(|open| open.scrollbar.clone())
            .expect("a view shows")
    });

    scrollbar.set_offset(5_000.0 * ROW_HEIGHT);
    launcher.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();

    let scroll = view_scroll(&launcher, cx);
    assert!(
        (scroll - 5_000.0 * ROW_HEIGHT).abs() < ROW_HEIGHT,
        "scrolled to {scroll}"
    );
    let asked = windows_asked(&port);
    assert!(
        asked
            .iter()
            .any(|window| window.start <= 5_000 && 5_000 < window.start + window.count),
        "no window around place 5 000: {asked:?}"
    );
}

// =========================================================
// A window that comes back short
// =========================================================

/// Whether every place the room shows is held by the shown tree.
fn shown_places_held(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update(cx, |launcher, _| {
        let room = launcher.list_viewport_height();
        launcher
            .view
            .as_mut()
            .is_some_and(|open| !open.misses_shown_places(room))
    })
}

#[gpui::test]
fn after_a_short_window_the_next_ask_starts_at_the_first_visible_place(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.scroll_view(46.0 * ROW_HEIGHT, cx)
    });
    cx.run_until_parked();
    let asked = windows_asked(&port);
    let [first] = &asked[..] else {
        panic!("one ask: {asked:?}");
    };

    // The gadget sends fewer places than asked, ending above the room's
    // last place.
    let delivered = first.visible.start + 2 - first.start;
    port.deliver(
        1,
        tree_update(1, 2, letters_tree(first.start, delivered, None, None), 0),
    );
    cx.run_until_parked();

    let asked = windows_asked(&port);
    let [second] = &asked[..] else {
        panic!("one ask after the short window: {asked:?}");
    };
    assert_eq!(
        second.start, second.visible.start,
        "the ask starts at the first visible place, with no page above"
    );
    assert!(second.start > first.start);
    assert_eq!(second.count, first.count, "with the same count");

    port.deliver(
        1,
        tree_update(
            1,
            3,
            letters_tree(second.start, second.count, None, None),
            0,
        ),
    );
    cx.run_until_parked();
    assert!(
        shown_places_held(&launcher, cx),
        "every shown place arrived within two calls"
    );
}

#[gpui::test]
fn a_grids_caption_stays_in_sight_under_the_room_wherever_the_grid_is_scrolled(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 200, false, cx);
    let room = cx.debug_bounds("view-area").expect("the room is drawn");
    let caption = cx
        .debug_bounds("view-grid-caption")
        .expect("the selected cell's caption shows with the selection at the top");
    assert!(
        caption.origin.y >= room.origin.y + room.size.height,
        "the caption stands under the room: {caption:?} {room:?}"
    );

    launcher.update(cx, |launcher, cx| launcher.scroll_view(100_000.0, cx));
    cx.run_until_parked();
    let scrolled = cx
        .debug_bounds("view-grid-caption")
        .expect("the caption stays when the grid scrolls");
    assert_eq!(scrolled.origin, caption.origin);
}

#[gpui::test]
fn a_grid_and_a_list_give_the_card_the_same_height(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_grid(&port, 200, false, cx);
    let with_grid = launcher.read_with(cx, |launcher, _| launcher.window_height());

    port.deliver(1, tree_update(1, 2, letters_tree(0, 50, None, None), 0));
    cx.run_until_parked();

    let with_list = launcher.read_with(cx, |launcher, _| launcher.window_height());
    assert_eq!(with_grid, with_list);
    assert!(
        cx.debug_bounds("view-grid-caption").is_none(),
        "a list has no caption"
    );
}

// =========================================================
// Focus and the keys that follow it (part C)
// =========================================================

use gpui::Focusable as _;
use torchsnap_gadget_ui_host::ValidateView as _;
use torchsnap_gadget_ui_host::model::Icons;

fn field_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.input.focus_handle(cx).is_focused(window)
    })
}

fn field_text(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.input.read(cx).text().to_string()
    })
}

fn action_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, _| {
        launcher.confirm_focus.1.is_focused(window)
    })
}

fn cancel_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, _| {
        launcher.confirm_focus.0.is_focused(window)
    })
}

/// Presses `key` and draws the frames a focus move asks for.
fn press_and_draw(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn in_content(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.content_focused(window, cx)
    })
}

/// The calculator's view under a notice with Open and Dismiss buttons.
fn calc_with_notice<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = on_fruit(port, false, cx);
    launcher.update(cx, |launcher, cx| {
        launcher.notice = Some("Clipboard could not start".to_owned());
        cx.notify();
    });
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn tab_walks_the_notices_buttons_and_comes_back_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    assert!(field_focused(&launcher, cx));

    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx), "Tab reached a notice button");
    cx.simulate_keystrokes("tab tab");
    assert!(
        field_focused(&launcher, cx),
        "the walk came back to the field"
    );

    cx.simulate_keystrokes("shift-tab");
    assert!(
        in_content(&launcher, cx),
        "Shift+Tab reached the last button"
    );
}

#[gpui::test]
fn tab_with_no_other_control_stays_on_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    cx.simulate_keystrokes("tab");
    assert!(field_focused(&launcher, cx));
    cx.simulate_keystrokes("shift-tab");
    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn return_on_a_focused_notice_button_runs_nothing_of_the_view(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    port.calls();
    cx.simulate_keystrokes("tab tab");
    assert!(in_content(&launcher, cx));

    cx.simulate_keystrokes("enter");

    assert!(
        !port
            .calls()
            .iter()
            .any(|call| matches!(call, ViewCall::Activate { .. })),
        "the selected stop ran"
    );
}

#[gpui::test]
fn the_arrows_leave_the_selection_alone_while_a_notice_button_has_focus(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    let before = selected(&launcher, cx);
    cx.simulate_keystrokes("tab");

    cx.simulate_keystrokes("down down pagedown up");

    assert_eq!(selected(&launcher, cx), before);
}

#[gpui::test]
fn escape_from_a_control_of_the_card_only_takes_focus_back_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    type_query(&launcher, "=12", cx);
    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx));

    cx.simulate_keystrokes("escape");

    assert!(field_focused(&launcher, cx));
    assert_eq!(field_text(&launcher, cx), "=12", "the query stayed");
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
            launcher.escape_hint(in_content, cx)
        })
    };
    assert_eq!(escape_hint(&launcher, cx), "Clear");

    cx.simulate_keystrokes("tab");
    assert_eq!(escape_hint(&launcher, cx), "Back to search");

    cx.simulate_keystrokes("escape");
    assert_eq!(escape_hint(&launcher, cx), "Clear");
}

#[gpui::test]
fn a_focused_button_that_leaves_the_card_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = calc_with_notice(&port, cx);
    cx.simulate_keystrokes("tab");
    assert!(in_content(&launcher, cx));

    launcher.update(cx, |launcher, cx| {
        launcher.notice = None;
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
    let keystroke = gpui::Keystroke::parse(key).expect("the test names a valid key");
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
        launcher.notice = Some("Clipboard could not start".to_owned());
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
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
    let room = cx.debug_bounds("view-area").expect("the room is drawn");
    cx.simulate_click(
        gpui::point(room.center().x, room.origin.y + gpui::px(120.0)),
        gpui::Modifiers::default(),
    );
    assert!(field_focused(&launcher, cx), "the click took focus");

    let before = selected(&launcher, cx);
    cx.simulate_keystrokes("down");
    assert_ne!(selected(&launcher, cx), before);
}

// =========================================================
// A split's panes
// =========================================================

/// A view of 30 notes beside the detail of `note 0`, under one line of
/// text, as the host's validator passes it; a grid of small cells with
/// `grid`.
fn split_tree(grid: bool, lines: usize) -> Arc<ViewTree> {
    // A detail of `lines` lines; a long one scrolls with a scrollbar of
    // its own.
    split_tree_of(
        grid,
        ui::vstack()
            .children((0..lines).map(|line| ui::Node::from(ui::text(format!("line {line}")))))
            .into(),
    )
}

/// The split view with `body` as the detail of its first note.
fn split_tree_of(grid: bool, body: ui::Node<String>) -> Arc<ViewTree> {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::text("Notes of today").key("title"))
        .child(split_of(grid, body))
        .into();
    validated(node)
}

/// The split of 30 notes beside the detail `body` of the first, alone as
/// the view's root: nothing stands above it, as in the clipboard history.
fn split_of(grid: bool, body: ui::Node<String>) -> ui::Node<String> {
    let notes: Vec<String> = (0..30).map(|note| format!("note {note}")).collect();
    let detail = ui::detail("note 0", body);
    let item = |note: &String| ui::item(note.as_str(), note.as_str());
    if grid {
        ui::with_detail(
            ui::grid("Notes", ui::CellSize::Small, ui::Aspect::Square).items(
                &notes,
                |note| note.as_str(),
                item,
            ),
            Some(detail),
        )
        .into()
    } else {
        ui::with_detail(
            ui::list("Notes").items(&notes, |note| note.as_str(), item),
            Some(detail),
        )
        .into()
    }
}

fn validated(node: ui::Node<String>) -> Arc<ViewTree> {
    Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    )
}

/// The launcher on the split view whose detail is `lines` lines of code
/// above a divider and facts, as the clipboard history sends them.
fn on_split_code(
    lines: usize,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let text = (0..lines)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    on_split_code_text(&text, cx)
}

/// [`on_split_code`] with `text` as the code. The stack and the facts carry
/// the keys `body` and `facts`, so the selectors are
/// `view-code:/#1/body/#0` and `view-facts:/#1/body/facts`.
fn on_split_code_text<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &'a mut VisualTestContext) {
    let body: ui::Node<String> = ui::vstack()
        .key("body")
        .gap(ui::Gap::Medium)
        .child(ui::code(text).wrap(true))
        .child(ui::divider())
        .child(ui::facts([("Type", "Text"), ("Copied", "52 min ago")]).key("facts"))
        .into();
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(validated(split_of(false, body))), None, None, 0),
    );
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    (port, launcher, cx)
}

/// The launcher on the split view after its first tree, laid out.
fn on_split(
    grid: bool,
    lines: usize,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(1, 1, Some(split_tree(grid, lines)), None, None, 0),
    );
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    (port, launcher, cx)
}

fn wheel_at(position: gpui::Point<gpui::Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_event(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-120.))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_wheel_over_the_detail_scrolls_it_and_leaves_the_list_where_it_is(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 40, cx);
    let detail = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    wheel_at(detail.center(), cx);
    assert_eq!(view_scroll(&launcher, cx), 0.0);

    let list = cx.debug_bounds("view-split-first").expect("the list pane");
    wheel_at(list.center(), cx);
    assert!(view_scroll(&launcher, cx) > 0.0, "the list scrolled");
}

#[gpui::test]
fn the_list_of_a_split_pages_in_its_pane_below_what_stands_above(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 1, cx);
    launcher.read_with(cx, |launcher, _| {
        let above = launcher
            .view
            .as_ref()
            .expect("the view is open")
            .measure
            .above;
        assert!(above > 0.0, "the title stands above the split");
    });
    let (_, pane, _, _) = box_of(cx, "view-split-first");
    let known = launcher.read_with(cx, |launcher, _| launcher.list_viewport_height());
    assert_eq!(known, pane);
}

#[gpui::test]
fn the_scrollbar_of_a_split_stands_in_the_list_pane(cx: &mut TestAppContext) {
    // A one-line detail draws no scrollbar, so the one found is the list's.
    let (_port, _launcher, cx) = on_split(false, 1, cx);
    let list = cx.debug_bounds("view-split-first").expect("the list pane");
    let thumb = cx
        .debug_bounds("scrollbar-thumb")
        .expect("the list overflows");
    assert!(list.contains(&thumb.center()), "{thumb:?} in {list:?}");
}

#[gpui::test]
fn a_grid_beside_a_detail_fits_its_columns_to_its_pane(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(true, 1, cx);
    let columns = launcher.update(cx, |launcher, _| {
        launcher
            .view
            .as_mut()
            .and_then(OpenedView::layout)
            .expect("a grid")
            .columns()
    });
    // Two fifths of the card, less the grid's insets, hold three cells of
    // the small class, and the arrow keys' column count is the same.
    assert_eq!(columns, 3);
    let keys = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().map(|v| v.columns())
    });
    assert_eq!(keys, Some(3));
}

// =========================================================
// Markdown links
// =========================================================

/// A heading's link, `#link0`, and a link at the start of a paragraph,
/// `#link1`.
const LINKS: &str = "# [Top](https://example.com/top)\n\n[next](https://example.com/n) after";

/// An inline titled `result` with a Copy action, the markdown of
/// [`LINKS`] keyed `notes`, and one item.
fn link_view(result: &str) -> Arc<ViewTree> {
    let fruit = ["apple"];
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", result, ui::text(result)).primary("Copy", "copy".to_owned()))
        .child(ui::markdown(LINKS).key("notes"))
        .child(ui::list("Fruit").items(
            &fruit,
            |name| *name,
            |name| ui::item(*name, *name).primary("Paste", format!("paste {name}")),
        ))
        .into();
    Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    )
}

fn opened_links(calls: &[ViewCall]) -> Vec<(u64, String)> {
    calls
        .iter()
        .filter_map(|call| match call {
            ViewCall::OpenLink { version, path, .. } => Some((*version, path.clone())),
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
    port.deliver(
        1,
        with_content(
            update(1, 1, Some(link_view("4")), None, None, 0),
            &[],
            &[("/notes", LINKS)],
        ),
    );
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A [`ViewPort`] that leaves the link and window hooks of
/// [`LauncherPort`] at their defaults.
struct DefaultViewHooks(Arc<ViewPort>);

impl LauncherPort for DefaultViewHooks {
    fn search(&self, query: String, sink: SearchSink) -> SearchHandle {
        self.0.search(query, sink)
    }

    fn execute(
        &self,
        source: &str,
        entry_id: &str,
        slot: ActionSlot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.0.execute(source, entry_id, slot, stamp)
    }

    fn execute_inline(
        &self,
        owner: &str,
        key: &str,
        serial: u64,
        slot: ActionSlot,
        stamp: UserStamp,
    ) -> Result<PostAction, SharedError> {
        self.0.execute_inline(owner, key, serial, slot, stamp)
    }

    fn icon_bytes(&self, icon: &EntryIcon) -> Option<IconBytes> {
        self.0.icon_bytes(icon)
    }

    fn route(&self, query: &str) -> Route {
        self.0.route(query)
    }

    fn view_prefix(&self, gadget: &str, view: &str) -> Option<String> {
        self.0.view_prefix(gadget, view)
    }

    fn open_view(
        &self,
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, OpenRefused> {
        self.0.open_view(request, sink)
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
        slot: ActionSlot,
        activation: crate::views::activation::UserActivation,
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
        .filter(|message| message.contains("the host did not open the link"))
        .collect();
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(dropped[0].contains("/notes#link1"), "{dropped:?}");
}

#[gpui::test]
fn a_click_on_a_link_asks_the_host_to_open_it_by_its_place_in_the_painted_tree(
    cx: &mut TestAppContext,
) {
    let (port, _launcher, cx) = on_link_view(cx);
    click_second_link(cx);
    assert_eq!(
        opened_links(&port.calls()),
        [(1, "/notes#link1".to_owned())]
    );
}

#[gpui::test]
fn a_link_in_the_views_inline_opens_through_the_host_and_a_click_beside_it_copies(
    cx: &mut TestAppContext,
) {
    const NOTE: &str = "[docs](https://example.com/docs) and more";
    let node: ui::Node<String> = ui::vstack()
        .child(
            ui::inline("result", "Docs", ui::markdown(NOTE).key("note"))
                .primary("Copy", "copy".to_owned()),
        )
        .into();
    let tree = Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    );
    let path = tree
        .inline()
        .expect("an inline")
        .content()
        .path()
        .to_owned();
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_content(
            update(1, 1, Some(tree), None, None, 0),
            &[],
            &[(&path, NOTE)],
        ),
    );
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    // The paragraph starts with the note's one link.
    click_second_link(cx);
    let calls = port.calls();
    assert_eq!(opened_links(&calls), [(1, format!("{path}#link0"))]);
    assert!(activations(&calls).is_empty(), "the link copies nothing");

    let frame = cx
        .debug_bounds(super::gadget_view::FRAME_ID)
        .expect("the inline is drawn");
    cx.simulate_click(
        gpui::point(
            frame.origin.x + frame.size.width - gpui::px(4.),
            frame.center().y,
        ),
        gpui::Modifiers::default(),
    );
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(
        activations(&calls)
            .into_iter()
            .map(|(_, _, slot)| slot)
            .collect::<Vec<_>>(),
        [ActionSlot::Primary]
    );
    assert!(opened_links(&calls).is_empty(), "the click opens no link");
}

#[gpui::test]
fn a_link_waits_out_the_dwell_of_a_change_the_user_did_not_make(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    // The view changes the selected inline on its own.
    port.deliver(
        1,
        with_content(
            view_update(1, 2, Some(link_view("5")), Vec::new(), Origin::Gadget),
            &[],
            &[("/notes", LINKS)],
        ),
    );
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    cx.executor()
        .advance_clock(CHANGE_DWELL - Duration::from_millis(1));
    click_second_link(cx);
    assert!(opened_links(&port.calls()).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );

    cx.executor().advance_clock(Duration::from_millis(1));
    click_second_link(cx);
    assert_eq!(
        opened_links(&port.calls()),
        [(2, "/notes#link1".to_owned())]
    );
}

// =========================================================
// Ctrl+D and Ctrl+U scroll a long detail from the field (C3)
// =========================================================

fn detail_scrolled(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.detail_scroll.borrow().handle.clone())
            .map_or(0.0, |handle| {
                torchsnap_ui::layout::detail_pane::scrolled(&handle)
            })
    })
}

fn has_scroll_hint(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .view_footer(false, cx)
            .hints
            .iter()
            .any(|hint| hint.label == "Scroll" && hint.also.is_some())
    })
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_an_overflowing_detail_from_the_field(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 60, cx);
    assert!(field_focused(&launcher, cx));
    let text = field_text(&launcher, cx);

    press(cx, "ctrl-d");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    let down = detail_scrolled(&launcher, cx);
    assert!(down > 0.0, "Ctrl+D scrolled the detail");

    press(cx, "ctrl-u");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(
        detail_scrolled(&launcher, cx) < down,
        "Ctrl+U scrolled it back"
    );
    assert_eq!(
        field_text(&launcher, cx),
        text,
        "Ctrl+U deleted in the field"
    );
}

/// Draws the frames a scroll of the code's list asks for.
fn settle_frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
}

/// How far the code of the shown detail is scrolled.
fn code_scrolled(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> f32 {
    launcher.read_with(cx, |launcher, cx| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.detail_scroll.borrow().code.clone())
            .map_or(0.0, |code| code.read(cx).metrics().offset)
    })
}

#[gpui::test]
fn ctrl_d_and_ctrl_u_scroll_the_code_of_a_long_detail_and_the_footer_names_them(
    cx: &mut TestAppContext,
) {
    let (_port, launcher, cx) = on_split_code(200, cx);
    assert!(has_scroll_hint(&launcher, cx), "no hint for a long code");
    press(cx, "ctrl-d");
    settle_frames(cx);
    let down = code_scrolled(&launcher, cx);
    assert!(down > 0.0, "Ctrl+D did not scroll the code");
    press(cx, "ctrl-u");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(
        code_scrolled(&launcher, cx) < down,
        "Ctrl+U did not scroll back"
    );
}

#[gpui::test]
fn the_footer_leaves_ctrl_d_out_for_a_code_detail_that_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split_code(1, cx);
    assert!(!has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn ctrl_u_deletes_in_the_field_when_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 1, cx);
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.set_query("=ab", window, cx)
    });
    cx.run_until_parked();

    press(cx, "ctrl-u");

    assert_eq!(
        field_text(&launcher, cx),
        "",
        "the field deleted to its start"
    );
}

#[gpui::test]
fn the_footer_names_ctrl_d_and_ctrl_u_while_the_detail_overflows(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 60, cx);
    assert!(has_scroll_hint(&launcher, cx));
}

#[gpui::test]
fn the_footer_leaves_ctrl_d_and_ctrl_u_out_while_the_detail_fits(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 1, cx);
    assert!(!has_scroll_hint(&launcher, cx));
}

// =========================================================
// Tab through a view's content (C4)
// =========================================================

/// Tabs once and draws the frames the focus move asks for.
fn tab(cx: &mut VisualTestContext) {
    press_and_draw(cx, "tab");
}

fn footer_primary(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.update_in(cx, |launcher, window, cx| {
        let in_content = launcher.content_focused(window, cx);
        launcher
            .view_footer(in_content, cx)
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
    assert!(in_content(&launcher, cx), "Tab reached the first link");
    tab(cx);
    press_and_release(cx, "enter");

    assert_eq!(
        opened_links(&port.calls()),
        [(1, "/notes#link1".to_owned())],
        "the second Tab reached the second link"
    );
}

#[gpui::test]
fn the_footer_says_where_the_focused_link_goes(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_link_view(cx);
    assert_ne!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com")
    );

    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com")
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_ne!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com"),
        "focus left the link"
    );
}

#[gpui::test]
fn a_focused_link_keeps_focus_when_the_next_tree_holds_it_again(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(
        1,
        with_content(
            update(1, 2, Some(link_view("5")), None, None, 0),
            &[],
            &[("/notes", LINKS)],
        ),
    );
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert!(in_content(&launcher, cx), "the link lost focus");
}

#[gpui::test]
fn a_focused_link_the_next_tree_drops_hands_focus_to_the_field(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    tab(cx);
    assert!(in_content(&launcher, cx));

    port.deliver(1, tree_update(1, 2, calc_tree(&["apple"], false), 0));
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();

    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn the_detail_pane_is_a_stop_of_tab_and_scrolls_by_line_while_focused(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split(false, 60, cx);
    tab(cx);
    assert!(in_content(&launcher, cx), "Tab reached the detail");

    press_and_release(cx, "down");
    cx.update(|window, cx| window.simulate_next_frame(cx));

    assert!(detail_scrolled(&launcher, cx) > 0.0);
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

/// The markdown of the display node above the inline.
const HEAD: &str = "[head](https://head.example.net/) above";

/// A view with a link in a display node above its inline, a link in the
/// inline, and the [`LINKS`] markdown below it.
fn inline_link_view() -> (Arc<ViewTree>, String) {
    const NOTE: &str = "[docs](https://docs.example.org/start) and more";
    let node: ui::Node<String> = ui::vstack()
        .child(ui::markdown(HEAD).key("head"))
        .child(
            ui::inline("result", "Docs", ui::markdown(NOTE).key("note"))
                .primary("Copy", "copy".to_owned()),
        )
        .child(ui::markdown(LINKS).key("notes"))
        .into();
    let tree = Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    );
    let path = tree
        .inline()
        .expect("an inline")
        .content()
        .path()
        .to_owned();
    (tree, path)
}

#[gpui::test]
fn the_tab_walk_takes_a_views_links_in_the_order_the_view_shows_them(cx: &mut TestAppContext) {
    const NOTE: &str = "[docs](https://docs.example.org/start) and more";
    let (tree, path) = inline_link_view();
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        with_content(
            update(1, 1, Some(tree), None, None, 0),
            &[],
            &[(path.as_str(), NOTE), ("/notes", LINKS), ("/head", HEAD)],
        ),
    );
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    port.calls();

    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens head.example.net"),
        "the link above the inline comes first"
    );
    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens docs.example.org"),
        "then the inline's"
    );
    press_and_release(cx, "enter");
    assert_eq!(opened_links(&port.calls()), [(1, format!("{path}#link0"))]);
    assert!(activations(&port.calls()).is_empty());

    tab(cx);
    assert_eq!(
        footer_primary(&launcher, cx).as_deref(),
        Some("Opens example.com"),
        "then the view's markdown below it"
    );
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
fn a_link_click_of_a_session_that_is_no_longer_shown_opens_nothing(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    let shown = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().expect("a view").session.id
    });

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link("/notes#link1".to_owned(), shown + 1, cx)
    });
    assert!(
        opened_links(&port.calls()).is_empty(),
        "an older session's click ran"
    );

    launcher.update(cx, |launcher, cx| {
        launcher.open_view_link("/notes#link1".to_owned(), shown, cx)
    });
    assert_eq!(opened_links(&port.calls()).len(), 1);
}

/// The link view with a delete on its item, a confirmation waiting.
fn link_view_asking(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let (port, launcher, cx) = on_link_view(cx);
    launcher.update(cx, |launcher, cx| {
        launcher.confirm = Some(super::super::confirm::Confirmation {
            slot: ActionSlot::Delete,
            label: "Delete".into(),
            title: "apple".into(),
            target: super::super::confirm::ConfirmTarget::ViewStop {
                version: 1,
                fingerprint: None,
                path: "/c/i0".into(),
                stop: item_stop("apple"),
            },
        });
        cx.notify();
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

#[gpui::test]
fn tab_then_return_in_one_frame_runs_no_row(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_link_view(cx);
    port.calls();
    // Tab and Return before any frame is drawn between them.
    cx.simulate_keystrokes("tab enter");
    assert!(in_content(&launcher, cx));
    assert!(
        activations(&port.calls()).is_empty(),
        "Return ran the selected stop"
    );
}

#[gpui::test]
fn ctrl_u_scrolls_a_long_detail_in_its_first_frame(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(1, update(1, 1, Some(split_tree(false, 60)), None, None, 0));
    cx.run_until_parked();

    press(cx, "ctrl-d");
    cx.update(|window, cx| window.simulate_next_frame(cx));

    assert!(detail_scrolled(&launcher, cx) > 0.0);
}

/// The launcher on a view of `node`, painted.
fn on_node(
    node: ui::Node<String>,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    let tree = Arc::new(
        node.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    );
    port.deliver(1, update(1, 1, Some(tree), None, None, 0));
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
    }
    cx.run_until_parked();
    (port, launcher, cx)
}

fn long_text(lines: usize) -> String {
    (0..lines).map(|line| format!("line {line}\n")).collect()
}

#[gpui::test]
fn a_views_code_is_a_stop_of_tab(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::code(long_text(200)).key("code"))
        .into();
    let (_port, launcher, cx) = on_node(node, cx);

    tab(cx);

    assert!(in_content(&launcher, cx), "Tab did not reach the code");
}

#[gpui::test]
fn a_views_scroll_area_is_a_stop_of_tab(cx: &mut TestAppContext) {
    let text =
        ui::vstack().children((0..80).map(|line| ui::Node::from(ui::text(format!("line {line}")))));
    let node: ui::Node<String> = ui::vstack().child(ui::scroll("notes", text)).into();
    let (_port, launcher, cx) = on_node(node, cx);

    tab(cx);

    assert!(
        in_content(&launcher, cx),
        "Tab did not reach the scroll area"
    );
}

#[gpui::test]
fn a_splits_content_pane_is_a_stop_and_scrolls_with_ctrl_d(cx: &mut TestAppContext) {
    let notes = ["a", "b"];
    let node: ui::Node<String> = ui::split(
        ui::Share::Half,
        ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note)),
        ui::vstack().children((0..80).map(|line| ui::Node::from(ui::text(format!("line {line}"))))),
    )
    .into();
    let (_port, launcher, cx) = on_node(node, cx);

    press(cx, "ctrl-d");
    cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "Ctrl+D did not scroll the content pane"
    );

    tab(cx);
    assert!(
        in_content(&launcher, cx),
        "Tab did not reach the content pane"
    );
}

// =========================================================
// A long wrapped text fills the detail pane of the real launcher
// =========================================================

#[gpui::test]
fn a_long_wrapped_text_fills_the_detail_pane_down_to_the_hairline_over_the_facts(
    cx: &mut TestAppContext,
) {
    // Words that wrap into many rows at the pane's width.
    let text = (0..400)
        .map(|word| format!("word{word}"))
        .collect::<Vec<_>>()
        .join(" ");
    let (_port, launcher, cx) = on_split_code_text(&text, cx);
    let code = cx
        .debug_bounds("view-code:/#1/body/#0")
        .expect("the detail's code");
    let hairline = cx
        .debug_bounds("view-detail-hairline")
        .expect("the hairline over the facts");

    // Nothing but the gap stands between the code and the hairline.
    let gap = torchsnap_gadget_ui::ui::Gap::Medium.points();
    let between = f32::from(hairline.top() - code.bottom());
    assert!(
        (between - gap).abs() <= 1.0,
        "the code ends {between} pt above the hairline, not {gap}: {code:?} {hairline:?}"
    );

    // Scrolled to its end, the code shows its last row inside its box.
    let list = launcher.read_with(cx, |launcher, _| {
        launcher
            .view
            .as_ref()
            .and_then(|open| open.detail_scroll.borrow().code.clone())
            .expect("the code's list")
    });
    list.update(cx, |list, cx| list.scroll_by(1.0e9, cx));
    settle_frames(cx);
    let metrics = list.read_with(cx, |list, _| list.metrics());
    assert!(
        metrics.is_scrollable(),
        "the text is long enough to scroll: {metrics:?}"
    );
    assert!(
        (metrics.viewport - f32::from(code.size.height)).abs() <= 1.0,
        "the list shows the code's whole box: {metrics:?} in {code:?}"
    );
    assert!(
        metrics.offset + metrics.viewport + 1.0 >= metrics.content,
        "the last row is cut off at the end of the scroll: {metrics:?}"
    );
}

// =========================================================
// What a detail holds is as tall as the pane lets it be
// =========================================================

/// The launcher on the split view whose detail is `detail`, laid out.
fn on_split_body(
    detail: ui::Node<String>,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let port = calc();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        1,
        update(
            1,
            1,
            Some(validated(split_of(false, detail))),
            None,
            None,
            0,
        ),
    );
    settle_frames(cx);
    (port, launcher, cx)
}

/// [`on_split_body`] with a detail of `body` above `facts` facts, as the
/// clipboard history sends it: a stack keyed `body`, with a divider before
/// the facts if `divider`. The children are `view-<kind>:/#1/body/#<n>`
/// and the facts `view-facts:/#1/body/facts`.
fn on_split_detail_shape(
    body: Vec<ui::Node<String>>,
    facts: usize,
    divider: bool,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let facts: Vec<(String, String)> = (0..facts)
        .map(|n| (format!("Fact {n}"), format!("value {n}")))
        .collect();
    let stack = ui::vstack().key("body").gap(ui::Gap::Medium).children(body);
    let stack = if divider {
        stack.child(ui::divider())
    } else {
        stack
    };
    on_split_body(stack.child(ui::facts(facts).key("facts")).into(), cx)
}

fn on_split_detail(
    body: Vec<ui::Node<String>>,
    facts: usize,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    on_split_detail_shape(body, facts, true, cx)
}

fn photo() -> ui::Node<String> {
    ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A photo")).into()
}

/// The box of `selector` in points: width, height, top and bottom.
fn box_of(cx: &mut VisualTestContext, selector: &'static str) -> (f32, f32, f32, f32) {
    let bounds = cx.debug_bounds(selector).expect(selector);
    (
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
        f32::from(bounds.top()),
        f32::from(bounds.bottom()),
    )
}

#[gpui::test]
fn a_picture_in_a_detail_is_no_taller_than_the_pane_and_keeps_four_by_three(
    cx: &mut TestAppContext,
) {
    // The picture's column is wider than the pane is tall at 4:3, so the
    // pane's height caps the box, which stays narrower than its column.
    for facts in [3, 9] {
        let (_port, _launcher, cx) = on_split_detail(vec![photo()], facts, cx);
        let (_, pane_height, _, _) = box_of(cx, "view-split-second");
        let (width, height, _, bottom) = box_of(cx, "view-image:/#1/body/#0");
        let (_, _, hairline_top, _) = box_of(cx, "view-detail-hairline");
        assert!(
            height < pane_height,
            "{facts} facts: {height} in {pane_height}"
        );
        assert!(
            (width - height * 4.0 / 3.0).abs() <= 1.0,
            "{facts} facts: {width} x {height} is not 4:3"
        );
        assert!(
            bottom <= hairline_top + 0.5,
            "{facts} facts: the picture ends at {bottom}, the facts start at {hairline_top}"
        );
        let (_, _, _, facts_bottom) = box_of(cx, "view-facts:/#1/body/facts");
        let (_, _, _, pane_bottom) = box_of(cx, "view-split-second");
        assert!(
            facts_bottom <= pane_bottom,
            "{facts} facts: the facts end at {facts_bottom}, the pane at {pane_bottom}"
        );
    }
}

#[gpui::test]
fn a_picture_with_text_above_it_scrolls_the_pane_and_stays_capped(cx: &mut TestAppContext) {
    let text = ui::text(long_text(60)).into();
    let (_port, _launcher, cx) = on_split_detail(vec![text, photo()], 3, cx);
    let (_, pane_height, _, _) = box_of(cx, "view-split-second");
    let (width, height, _, _) = box_of(cx, "view-image:/#1/body/#1");
    assert!(height < pane_height, "{height} in {pane_height}");
    assert!(
        (width - height * 4.0 / 3.0).abs() <= 1.0,
        "{width} x {height} is not 4:3"
    );
    let (_, _, hairline_top, _) = box_of(cx, "view-detail-hairline");
    let (_, _, _, facts_bottom) = box_of(cx, "view-facts:/#1/body/facts");
    let (_, _, _, pane_bottom) = box_of(cx, "view-split-second");
    assert!(hairline_top < facts_bottom && facts_bottom <= pane_bottom);
}

#[gpui::test]
fn code_that_does_not_wrap_stays_inside_the_pane_and_scrolls_itself(cx: &mut TestAppContext) {
    let code = ui::code(long_text(300)).into();
    let (_port, _launcher, cx) = on_split_detail(vec![code], 3, cx);
    let (_, pane_height, _, _) = box_of(cx, "view-split-second");
    let (_, code_height, _, code_bottom) = box_of(cx, "view-code:/#1/body/#0");
    let (_, _, hairline_top, _) = box_of(cx, "view-detail-hairline");
    assert!(code_height < pane_height, "{code_height} in {pane_height}");
    assert!(
        code_bottom <= hairline_top,
        "{code_bottom} over {hairline_top}"
    );
    assert!(
        code_height > pane_height / 2.0,
        "the code takes the room: {code_height} of {pane_height}"
    );
}

#[gpui::test]
fn a_short_code_that_does_not_wrap_keeps_its_own_height(cx: &mut TestAppContext) {
    let code = ui::code("one\ntwo\nthree").into();
    let (_port, _launcher, cx) = on_split_detail(vec![code], 3, cx);
    let (_, code_height, _, _) = box_of(cx, "view-code:/#1/body/#0");
    assert_eq!(
        code_height,
        3.0 * torchsnap_ui::text::code_view::CODE_LINE_HEIGHT
    );
}

#[gpui::test]
fn a_scroll_area_in_a_detail_stays_inside_the_pane_and_scrolls(cx: &mut TestAppContext) {
    let lines: Vec<ui::Node<String>> = (0..80)
        .map(|line| ui::text(format!("line {line}")).into())
        .collect();
    let area = ui::scroll("notes", ui::vstack().children(lines)).into();
    let (_port, _launcher, cx) = on_split_detail(vec![area], 3, cx);
    let (_, pane_height, _, _) = box_of(cx, "view-split-second");
    let (_, area_height, _, area_bottom) = box_of(cx, "view-scroll:/#1/body/notes");
    let (_, _, hairline_top, _) = box_of(cx, "view-detail-hairline");
    assert!(area_height < pane_height, "{area_height} in {pane_height}");
    assert!(
        area_bottom <= hairline_top,
        "{area_bottom} over {hairline_top}"
    );
}

/// The distance from the end of a box to the bottom of the pane: the
/// pane's border and its padding.
fn under_the_facts() -> f32 {
    torchsnap_ui::layout::detail_pane::DetailPane::BORDER + super::gadget_view::PANE_PADDING
}

/// Bodies a detail may have: a line, an emoji, a picture and a long text.
fn detail_bodies() -> Vec<(&'static str, ui::Node<String>)> {
    vec![
        ("one line", ui::code("hello").wrap(true).into()),
        ("emoji", ui::code("\u{1F600}").wrap(true).into()),
        ("picture", photo()),
        ("long text", ui::code(long_text(200)).wrap(true).into()),
    ]
}

#[gpui::test]
fn the_facts_of_a_detail_sit_at_the_bottom_of_the_pane_at_their_natural_height(
    cx: &mut TestAppContext,
) {
    // 2, 3 and 9 facts take one, two and four rows of the pane's width.
    for facts in [2, 3, 9] {
        for (name, body) in detail_bodies() {
            let (_port, _launcher, cx) = on_split_detail(vec![body], facts, cx);
            let (_, _, _, pane_bottom) = box_of(cx, "view-split-second");
            let (_, height, _, bottom) = box_of(cx, "view-facts:/#1/body/facts");
            assert_eq!(
                bottom,
                pane_bottom - under_the_facts(),
                "{name}, {facts} facts: the facts end one padding above the pane's bottom"
            );
            let mut tops: Vec<f32> = (0..facts)
                .map(|n| f32::from(fact_cell(cx, n).top()))
                .collect();
            tops.dedup();
            let rows = tops.len() as f32;
            let cell = HOST_FACT_CELL_HEIGHT;
            assert_eq!(
                height,
                rows * cell + (rows - 1.0) * super::gadget_view::FACT_ROW_GAP,
                "{name}, {facts} facts: {rows} rows of cells"
            );
        }
    }
}

const HOST_FACT_CELL_HEIGHT: f32 = torchsnap_gadget_ui::ui::layout::HOST.text_caption
    + super::gadget_view::FACT_CELL_GAP
    + torchsnap_gadget_ui::ui::layout::HOST.text_body;

fn fact_cell(cx: &mut VisualTestContext, index: usize) -> gpui::Bounds<gpui::Pixels> {
    let selector: &'static str = format!("view-fact:/#1/body/facts:{index}").leak();
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("fact {index} is drawn"))
}

#[gpui::test]
fn a_detail_that_fits_its_pane_has_nothing_to_scroll_and_a_long_one_has(cx: &mut TestAppContext) {
    for (name, body) in detail_bodies() {
        let long = name == "long text";
        let (_port, launcher, cx) = on_split_detail(vec![body], 3, cx);
        let overflows = launcher.read_with(cx, |launcher, _| {
            let open = launcher.view.as_ref().expect("the view");
            let state = open.detail_scroll.borrow();
            state.overflows()
        });
        assert_eq!(overflows, long, "{name}: the owner sees an overflow");
    }
}

#[gpui::test]
fn the_body_and_the_facts_stand_one_stack_gap_apart(cx: &mut TestAppContext) {
    // A long text fills the pane, so nothing but the gap stands between it
    // and the hairline, and the gap again between the hairline and the facts.
    let (_, long_text) = detail_bodies().pop().expect("the long text");
    let (_port, _launcher, cx) = on_split_detail(vec![long_text], 3, cx);
    let (_, _, _, code_bottom) = box_of(cx, "view-code:/#1/body/#0");
    let (_, hairline, hairline_top, hairline_bottom) = box_of(cx, "view-detail-hairline");
    let (_, _, facts_top, _) = box_of(cx, "view-facts:/#1/body/facts");
    let gap = torchsnap_gadget_ui::ui::Gap::Medium.points();
    assert_eq!(hairline_top - code_bottom, gap);
    assert_eq!(hairline, torchsnap_gadget_ui::ui::layout::HOST.divider);
    assert_eq!(facts_top - hairline_bottom, gap);
}

#[gpui::test]
fn a_detail_whose_stack_does_not_end_in_facts_is_drawn_as_one(cx: &mut TestAppContext) {
    let stack = ui::vstack()
        .key("body")
        .child(ui::facts([("Type", "Text")]).key("facts"))
        .child(ui::text("after the facts").key("after"));
    let (_port, _launcher, cx) = on_split_body(stack.into(), cx);
    let (_, _, pane_top, _) = box_of(cx, "view-split-second");
    let (_, _, facts_top, _) = box_of(cx, "view-facts:/#1/body/facts");
    assert!(
        facts_top - pane_top < 40.0,
        "{facts_top} in a pane at {pane_top}"
    );
    assert!(cx.debug_bounds("view-detail-hairline").is_none());
}

#[gpui::test]
fn facts_alone_in_a_detail_are_drawn_as_one(cx: &mut TestAppContext) {
    let stack = ui::vstack()
        .key("body")
        .child(ui::facts([("Type", "Text")]).key("facts"));
    let (_port, _launcher, cx) = on_split_body(stack.into(), cx);
    let (_, _, pane_top, _) = box_of(cx, "view-split-second");
    let (_, _, facts_top, _) = box_of(cx, "view-facts:/#1/body/facts");
    assert!(
        facts_top - pane_top < 40.0,
        "{facts_top} in a pane at {pane_top}"
    );
    assert!(cx.debug_bounds("view-detail-hairline").is_none());
}

#[gpui::test]
fn a_long_text_scrolls_inside_the_detail_and_the_facts_stay_in_view(cx: &mut TestAppContext) {
    let text = ui::text(long_text(200)).into();
    let (_port, launcher, cx) = on_split_detail(vec![text], 3, cx);
    let (_, _, _, pane_bottom) = box_of(cx, "view-split-second");
    let (_, _, _, facts_bottom) = box_of(cx, "view-facts:/#1/body/facts");
    assert!(facts_bottom <= pane_bottom);
    let overflows = launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view");
        let state = open.detail_scroll.borrow();
        state.overflows()
    });
    assert!(overflows, "the owner sees no overflow");
}

#[gpui::test]
fn a_wrapped_text_fills_the_pane_down_to_the_hairline(cx: &mut TestAppContext) {
    // A short text, a paragraph that wraps into a few rows and a line the
    // wrapper breaks inside the word all take the whole height, which a
    // short one does not use up with its rows.
    let paragraph = (0..40)
        .map(|word| format!("word{word}"))
        .collect::<Vec<_>>()
        .join(" ");
    let url = format!("https://example.org/{}", "path/".repeat(40));
    for (name, text) in [
        ("short", "one\ntwo".to_owned()),
        ("paragraph", paragraph),
        ("url", url),
    ] {
        let (_port, launcher, cx) = on_split_detail(vec![ui::code(text).wrap(true).into()], 3, cx);
        let (_, height, _, bottom) = box_of(cx, "view-code:/#1/body/#0");
        let (_, _, hairline_top, _) = box_of(cx, "view-detail-hairline");
        let gap = torchsnap_gadget_ui::ui::Gap::Medium.points();
        assert_eq!(hairline_top - bottom, gap, "{name}");
        assert!(height > 60.0, "{name}: {height}");
        let scrollable = launcher.read_with(cx, |launcher, cx| {
            let open = launcher.view.as_ref().expect("the view");
            let list = open.detail_scroll.borrow().code.clone().expect("the list");
            list.read(cx).metrics().is_scrollable()
        });
        assert!(!scrollable, "{name}: the code scrolls");
    }
}

#[gpui::test]
fn a_wrapped_text_in_a_detail_without_facts_fills_the_pane(cx: &mut TestAppContext) {
    let stack = ui::vstack()
        .key("body")
        .child(ui::code("one\ntwo").wrap(true));
    let (_port, _launcher, cx) = on_split_body(stack.into(), cx);
    let (_, _, _, pane_bottom) = box_of(cx, "view-split-second");
    let (_, _, _, code_bottom) = box_of(cx, "view-code:/#1/body/#0");
    assert!(
        (pane_bottom - code_bottom - under_the_facts()).abs() <= 1.0,
        "{code_bottom} in a pane ending at {pane_bottom}"
    );
}

#[gpui::test]
fn a_wrapped_text_under_a_picture_that_takes_the_pane_keeps_a_few_lines(cx: &mut TestAppContext) {
    let both: ui::Node<String> = ui::vstack()
        .child(ui::image(
            ui::ImageRef::key("photo"),
            ui::Alt::text("A photo"),
        ))
        .child(ui::code("one\ntwo").wrap(true))
        .into();
    let (_port, _launcher, cx) = on_split_detail(vec![both], 3, cx);
    let (_, height, _, _) = box_of(cx, "view-code:/#1/body/#0/#1");
    assert!(height >= 60.0, "{height}");
}

#[gpui::test]
fn a_fact_stands_as_its_label_over_its_value_and_facts_wrap_into_rows(cx: &mut TestAppContext) {
    let (_port, _launcher, cx) = on_split_detail(vec![ui::code("hello").wrap(true).into()], 3, cx);
    let (first, second, third) = (fact_cell(cx, 0), fact_cell(cx, 1), fact_cell(cx, 2));
    assert_eq!(first.top(), second.top(), "two cells share a row");
    assert!(second.left() > first.right(), "the cells have a gap");
    assert_eq!(
        first.left(),
        third.left(),
        "the row wraps to the first column"
    );
    assert_eq!(
        f32::from(third.top() - first.bottom()),
        super::gadget_view::FACT_ROW_GAP
    );
    assert_eq!(
        f32::from(first.size.width),
        super::gadget_view::FACT_CELL_WIDTH
    );
    assert_eq!(f32::from(first.size.height), HOST_FACT_CELL_HEIGHT);
}

#[gpui::test]
fn the_footer_draws_one_hairline_above_the_facts_with_a_divider_or_without(
    cx: &mut TestAppContext,
) {
    for divider in [true, false] {
        let body = vec![ui::code("hello").wrap(true).into()];
        let (_port, _launcher, cx) = on_split_detail_shape(body, 3, divider, cx);
        // The gadget's own divider is absorbed by the footer's hairline.
        assert!(
            cx.debug_bounds("view-divider:/#1/body/#1").is_none(),
            "divider {divider}: the gadget's divider is drawn as well"
        );
        let (_, _, facts_top, _) = box_of(cx, "view-facts:/#1/body/facts");
        let (_, _, _, hairline_bottom) = box_of(cx, "view-detail-hairline");
        assert_eq!(
            facts_top - hairline_bottom,
            torchsnap_gadget_ui::ui::Gap::Medium.points(),
            "divider {divider}: the stack's gap lies between hairline and facts"
        );
    }
}

// =========================================================
// The split takes the height the card leaves the view
// =========================================================

/// The height of the area the view is drawn in.
fn view_area_height(cx: &mut VisualTestContext) -> f32 {
    box_of(cx, "view-area").1
}

#[gpui::test]
fn the_list_takes_two_fifths_of_the_card_and_the_detail_the_rest_of_the_views_height(
    cx: &mut TestAppContext,
) {
    let (_port, _launcher, cx) = on_split_detail(vec![photo()], 3, cx);
    let (list_width, _, _, _) = box_of(cx, "view-split-first");
    let (detail_width, detail_height, _, _) = box_of(cx, "view-split-second");
    assert_eq!(list_width, 272.0);
    assert_eq!(detail_width, 680.0 - 272.0 - 1.0);
    assert_eq!(detail_height, view_area_height(cx));
}

#[gpui::test]
fn content_above_the_split_takes_its_height_and_the_panes_the_rest(cx: &mut TestAppContext) {
    let (_port, _launcher, cx) = on_split(false, 1, cx);
    let (_, above, _, _) = box_of(cx, "view-split-above");
    let (_, pane, _, _) = box_of(cx, "view-split-second");
    assert!(above > 0.0);
    assert_eq!(above + pane, view_area_height(cx));
}

#[gpui::test]
fn content_above_taller_than_the_view_leaves_the_list_one_row(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .children((0..60).map(|line| {
            ui::Node::from(ui::text(format!("above {line}")).key(format!("above{line}")))
        }))
        .child(split_of(false, ui::text("detail").into()))
        .into();
    let (_port, _launcher, cx) = on_node(node, cx);
    let (_, pane, _, _) = box_of(cx, "view-split-second");
    assert_eq!(pane, ROW_HEIGHT);
}

#[gpui::test]
fn a_pane_of_content_of_its_own_fills_the_second_pane(cx: &mut TestAppContext) {
    let notes = ["a", "b"];
    let node: ui::Node<String> = ui::split(
        ui::Share::Half,
        ui::list("Notes").items(&notes, |note| *note, |note| ui::item(*note, *note)),
        ui::vstack().children((0..40).map(|line| ui::Node::from(ui::text(format!("line {line}"))))),
    )
    .into();
    let (_port, _launcher, cx) = on_node(node, cx);
    let (width, height, _, _) = box_of(cx, "view-split-content");
    assert_eq!(height, view_area_height(cx));
    assert_eq!(width, 340.0 - 1.0);
}

#[gpui::test]
fn the_detail_of_another_item_starts_at_its_top(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_split(false, 40, cx);
    let detail = cx
        .debug_bounds("view-split-second")
        .expect("the detail pane");
    wheel_at(detail.center(), cx);
    assert!(
        detail_scrolled(&launcher, cx) > 0.0,
        "the wheel scrolled the detail"
    );

    press(cx, "down");
    let other = ui::detail(
        "note 1",
        ui::vstack().children((0..40).map(|line| ui::Node::from(ui::text(format!("b {line}"))))),
    );
    let notes: Vec<String> = (0..30).map(|note| format!("note {note}")).collect();
    let node: ui::Node<String> = ui::vstack()
        .child(ui::text("Notes of today").key("title"))
        .child(ui::with_detail(
            ui::list("Notes").items(
                &notes,
                |note| note.as_str(),
                |note| ui::item(note.as_str(), note.as_str()),
            ),
            Some(other),
        ))
        .into();
    port.deliver(1, update(1, 2, Some(validated(node)), None, None, 0));
    settle_frames(cx);
    assert_eq!(detail_scrolled(&launcher, cx), 0.0);
}

#[gpui::test]
fn a_view_pages_by_the_height_of_the_pane_its_list_scrolls_in(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split_detail(vec![photo()], 3, cx);
    let (_, pane, _, _) = box_of(cx, "view-split-first");
    let known = launcher.read_with(cx, |launcher, _| launcher.list_viewport_height());
    assert_eq!(known, pane);
    // Without a split the list's pane is what the display nodes leave.
    let (_port, launcher, cx) = on_inline_over_list(cx);
    let (_, pane, _, _) = box_of(cx, "view-list-pane");
    let known = launcher.read_with(cx, |launcher, _| launcher.list_viewport_height());
    assert_eq!(known, pane);
}

#[gpui::test]
fn before_its_first_frame_a_view_pages_by_the_whole_card(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_split_detail(vec![photo()], 3, cx);
    let (laid_out, card) = launcher.update(cx, |launcher, _| {
        let laid_out = launcher.list_viewport_height();
        // The state of a view that no frame has laid out yet.
        launcher
            .view
            .as_mut()
            .expect("the view")
            .measure
            .list_viewport = None;
        (laid_out, launcher.frame_card_height())
    });
    let before = launcher.read_with(cx, |launcher, _| launcher.list_viewport_height());
    assert_eq!(before, card);
    assert!(laid_out < card, "{laid_out} in a card of {card}");
}

// =========================================================
// A view without a split: the display nodes and the list share the height
// =========================================================

/// A view of `above` over a list of 30 notes.
fn on_view_over_list(
    above: Vec<ui::Node<String>>,
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let notes: Vec<String> = (0..30).map(|note| format!("note {note}")).collect();
    let node: ui::Node<String> = ui::vstack()
        .children(above)
        .child(ui::list("Notes").items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        ))
        .into();
    on_node(node, cx)
}

#[gpui::test]
fn a_picture_above_a_list_shrinks_to_leave_the_list_a_row_and_stays_put_while_it_scrolls(
    cx: &mut TestAppContext,
) {
    let picture = ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A photo"))
        .key("photo")
        .into();
    let (_port, _launcher, cx) = on_view_over_list(vec![picture], cx);
    let (_, area, area_top, area_bottom) = box_of(cx, "view-area");
    let (width, height, top, bottom) = box_of(cx, "view-image:/photo");
    assert!(
        height < area,
        "the picture is capped by the area: {height} in {area}"
    );
    assert!(
        (width - height * 4.0 / 3.0).abs() <= 1.0,
        "the capped box keeps its 4:3 shape: {width} x {height}"
    );
    assert!(
        bottom + ROW_HEIGHT <= area_bottom + 0.5,
        "the list keeps a row: the picture ends at {bottom}, the area at {area_bottom}"
    );
    assert!(top >= area_top);
    assert!(width <= 680.0, "{width}");

    let list = cx.debug_bounds("view-list-pane").expect("the list's pane");
    wheel_at(list.center(), cx);
    let (_, _, scrolled_top, _) = box_of(cx, "view-image:/photo");
    assert_eq!(
        scrolled_top, top,
        "the picture stays while the list scrolls"
    );
    let first = cx.debug_bounds("view-row:/#1/note 0");
    assert!(
        first.is_none_or(|row| f32::from(row.top()) < f32::from(list.top())),
        "the list scrolled under its own top"
    );
}

#[gpui::test]
fn display_nodes_above_a_list_take_their_natural_height_and_the_list_the_rest(
    cx: &mut TestAppContext,
) {
    let title = ui::text("Notes of today").key("title").into();
    let (_port, _launcher, cx) = on_view_over_list(vec![title], cx);
    let (_, _, area_top, area_bottom) = box_of(cx, "view-area");
    let (_, _, _, title_bottom) = box_of(cx, "view-text:/title");
    let (_, list_height, list_top, list_bottom) = box_of(cx, "view-list-pane");
    assert!(list_top >= title_bottom, "the list starts under the title");
    assert_eq!(list_bottom, area_bottom, "the list reaches the area's end");
    assert!(list_height > ROW_HEIGHT);
    assert!(
        title_bottom - area_top < 60.0,
        "the title keeps its own height"
    );
}

#[gpui::test]
fn a_box_the_view_caps_follows_the_align_of_its_stack(cx: &mut TestAppContext) {
    for align in [
        ui::Align::Start,
        ui::Align::Center,
        ui::Align::End,
        ui::Align::Stretch,
    ] {
        let column = ui::vstack()
            .key("col")
            .align(align)
            .child(ui::image(ui::ImageRef::key("photo"), ui::Alt::text("A photo")).key("img"))
            .child(ui::text("A caption").key("cap"));
        let (_port, _launcher, cx) = on_node(column.into(), cx);
        let (width, height, _, _) = box_of(cx, "view-image:/col/img");
        let view_left = f32::from(cx.debug_bounds("view-column").expect("the view").left());
        let left = f32::from(
            cx.debug_bounds("view-image:/col/img")
                .expect("image")
                .left(),
        ) - view_left;
        // The column spans the card less the display nodes' inset on both
        // sides, and the area's height caps the box at 4:3.
        let (column_left, column_width) = (16.0, 680.0 - 2.0 * 16.0);
        assert!(
            (width - height * 4.0 / 3.0).abs() <= 1.0 && width < column_width,
            "{align:?}: {width} x {height}"
        );
        let expected = match align {
            ui::Align::Center => column_left + (column_width - width) / 2.0,
            ui::Align::End => column_left + column_width - width,
            _ => column_left,
        };
        assert!(
            (left - expected).abs() <= 1.0,
            "{align:?}: the box starts at {left} and not at {expected}"
        );
    }
}

#[gpui::test]
fn long_code_in_a_view_without_a_list_takes_the_area_and_scrolls_itself(cx: &mut TestAppContext) {
    let node: ui::Node<String> = ui::vstack()
        .child(ui::code(long_text(1000)).key("code"))
        .into();
    let (_port, _launcher, cx) = on_node(node, cx);
    let (_, area, _, _) = box_of(cx, "view-area");
    let (_, code, _, _) = box_of(cx, "view-code:/code");
    assert!(code <= area, "{code} in an area of {area}");
    assert!(
        code > area / 2.0,
        "the code takes the area: {code} of {area}"
    );
}

/// A view of 40 lines of text, in a scroll area keyed `log` if `scrolling`.
fn lines_view(scrolling: bool, before: usize) -> ui::Node<String> {
    let texts: Vec<ui::Node<String>> = (0..40)
        .map(|line| {
            ui::text(format!("line {line}"))
                .key(format!("l{line}"))
                .into()
        })
        .collect();
    let lines = ui::vstack().key("lines").children(texts);
    let body: ui::Node<String> = if scrolling {
        ui::scroll("log", lines).into()
    } else {
        lines.into()
    };
    ui::vstack()
        .children((0..before).map(|index| ui::Node::from(ui::text(format!("note {index}")))))
        .child(body)
        .into()
}

/// How far the first line of `lines_view` stands above where it starts.
fn first_line_top(cx: &mut VisualTestContext, scrolling: bool) -> f32 {
    let selector = if scrolling {
        "view-text:/log/lines/l0"
    } else {
        "view-text:/lines/l0"
    };
    box_of(cx, selector).2
}

#[gpui::test]
fn what_does_not_fit_a_view_without_a_list_is_clipped_and_a_scroll_node_scrolls(
    cx: &mut TestAppContext,
) {
    // Forty lines are taller than the area. Bare, the last one lies outside
    // it and a wheel moves nothing; in a scroll node the area scrolls.
    let (_port, _launcher, cx) = on_node(lines_view(false, 0), cx);
    let (_, area, area_top, _) = box_of(cx, "view-area");
    let (_, _, _, last_bottom) = box_of(cx, "view-text:/lines/l39");
    assert!(last_bottom > area_top + area, "the last line is clipped");
    // The node gives way to the area and clips its text.
    let (_, kept, _, _) = box_of(cx, "view-display-0");
    assert!(
        kept <= area,
        "the node is {kept} high in an area of {area}, it clips its text"
    );
    let top = first_line_top(cx, false);
    let room = cx.debug_bounds("view-area").expect("the area");
    wheel_at(room.center(), cx);
    assert_eq!(
        first_line_top(cx, false),
        top,
        "the wheel moved a clipped view"
    );

    let (_port, _launcher, cx) = on_node(lines_view(true, 0), cx);
    let (_, scroll_height, _, _) = box_of(cx, "view-scroll:/log");
    let (_, area, _, _) = box_of(cx, "view-area");
    assert!(
        scroll_height <= area,
        "{scroll_height} in an area of {area}"
    );
    let top = first_line_top(cx, true);
    let scroll = cx
        .debug_bounds("view-scroll:/log")
        .expect("the scroll node");
    wheel_at(scroll.center(), cx);
    assert!(first_line_top(cx, true) < top, "the scroll node scrolled");
}

#[gpui::test]
fn a_scroll_node_keeps_its_offset_when_a_sibling_without_a_key_appears(cx: &mut TestAppContext) {
    let (port, _launcher, cx) = on_node(lines_view(true, 0), cx);
    let scroll = cx
        .debug_bounds("view-scroll:/log")
        .expect("the scroll node");
    wheel_at(scroll.center(), cx);
    let scrolled = box_of(cx, "view-scroll:/log").2 - first_line_top(cx, true);
    assert!(scrolled > 0.0, "the wheel scrolled the area");

    let node = lines_view(true, 1);
    port.deliver(1, update(1, 2, Some(validated(node)), None, None, 0));
    settle_frames(cx);
    let after = box_of(cx, "view-scroll:/log").2 - first_line_top(cx, true);
    assert_eq!(after, scrolled);
}

/// A view of an inline over a list of 30 notes.
fn on_inline_over_list(
    cx: &mut TestAppContext,
) -> (Arc<ViewPort>, Entity<Launcher>, &mut VisualTestContext) {
    let notes: Vec<String> = (0..30).map(|note| format!("note {note}")).collect();
    let node: ui::Node<String> = ui::vstack()
        .child(ui::inline("result", "Result", ui::text("42")))
        .child(ui::list("Notes").items(
            &notes,
            |note| note.as_str(),
            |note| ui::item(note.as_str(), note.as_str()),
        ))
        .into();
    on_node(node, cx)
}

#[gpui::test]
fn page_down_from_the_inline_selects_the_last_row_the_list_pane_shows(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_inline_over_list(cx);
    assert_eq!(selected(&launcher, cx), Some(inline_stop()));
    let (_, pane, _, _) = box_of(cx, "view-list-pane");
    press(cx, "pagedown");
    settle_frames(cx);
    let index = launcher.read_with(cx, |launcher, _| {
        launcher.view.as_ref().and_then(|open| open.selected_index)
    });
    let rows = (pane / ROW_HEIGHT).floor() as usize;
    assert_eq!(
        index,
        Some(rows - 1),
        "the pane of {pane} points holds {rows} rows"
    );
}

#[gpui::test]
fn a_wheel_step_over_a_view_with_an_inline_changes_no_measure(cx: &mut TestAppContext) {
    let (_port, launcher, cx) = on_inline_over_list(cx);
    let before = launcher.read_with(cx, |launcher, _| launcher.view.as_ref().map(|o| o.measure));
    let list = cx.debug_bounds("view-list-pane").expect("the list's pane");
    wheel_at(list.center(), cx);
    settle_frames(cx);
    let scrolled = view_scroll(&launcher, cx);
    assert!(scrolled > 0.0, "the wheel scrolled the list");
    let after = launcher.read_with(cx, |launcher, _| launcher.view.as_ref().map(|o| o.measure));
    assert_eq!(after, before, "scrolling re-measured the view");
}

/// A stack of 60 lines of text keyed `inner`, which is taller than any pane.
fn tall_inner_stack() -> ui::Node<String> {
    let lines: Vec<ui::Node<String>> = (0..60)
        .map(|line| {
            ui::text(format!("line {line}"))
                .key(format!("l{line}"))
                .into()
        })
        .collect();
    ui::vstack().key("inner").children(lines).into()
}

#[gpui::test]
fn a_nested_stack_taller_than_the_detail_keeps_its_height_and_the_pane_scrolls(
    cx: &mut TestAppContext,
) {
    let after: ui::Node<String> = ui::text("after the stack").key("after").into();
    let (_port, launcher, cx) = on_split_detail(vec![tall_inner_stack(), after], 3, cx);
    let (_, _, _, last_bottom) = box_of(cx, "view-text:/#1/body/inner/l59");
    let (_, _, after_top, _) = box_of(cx, "view-text:/#1/body/after");
    assert!(
        last_bottom <= after_top,
        "the stack's last line ends at {last_bottom}, the text after it starts at {after_top}"
    );
    let overflows = launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("the view");
        let state = open.detail_scroll.borrow();
        state.overflows()
    });
    assert!(overflows, "the pane scrolls what the stack takes beyond it");
}

#[gpui::test]
fn a_nested_stack_above_a_split_keeps_its_height_and_the_node_after_it_stands_below(
    cx: &mut TestAppContext,
) {
    let node: ui::Node<String> = ui::vstack()
        .child(tall_inner_stack())
        .child(ui::text("after the stack").key("after"))
        .child(split_of(false, ui::text("detail").into()))
        .into();
    let (_port, _launcher, cx) = on_node(node, cx);
    let (_, _, _, last_bottom) = box_of(cx, "view-text:/inner/l59");
    let (_, _, after_top, _) = box_of(cx, "view-text:/after");
    assert!(
        last_bottom <= after_top,
        "the stack's last line ends at {last_bottom}, the text after it starts at {after_top}"
    );
}

#[gpui::test]
fn text_above_a_list_gives_way_so_the_list_keeps_a_row_in_sight(cx: &mut TestAppContext) {
    // A stack of 60 lines is taller than the area. As above a split, it is
    // clipped and the list keeps at least one row inside the area.
    let (_port, _launcher, cx) = on_view_over_list(vec![tall_inner_stack()], cx);
    let (_, _, _, area_bottom) = box_of(cx, "view-area");
    let (_, pane, pane_top, pane_bottom) = box_of(cx, "view-list-pane");
    assert!(pane >= ROW_HEIGHT, "the list's pane is {pane} points high");
    assert!(
        pane_bottom <= area_bottom + 0.5,
        "the pane ends at {pane_bottom}, the area at {area_bottom} (it starts at {pane_top})"
    );
}

#[gpui::test]
fn a_short_scroll_area_in_a_detail_is_as_tall_as_its_content(cx: &mut TestAppContext) {
    let lines: Vec<ui::Node<String>> = (0..2)
        .map(|line| {
            ui::text(format!("line {line}"))
                .key(format!("l{line}"))
                .into()
        })
        .collect();
    let area = ui::scroll("notes", ui::vstack().key("lines").children(lines)).into();
    let (_port, _launcher, cx) = on_split_detail(vec![area], 3, cx);
    let (_, area_height, _, _) = box_of(cx, "view-scroll:/#1/body/notes");
    let (_, _, first_top, _) = box_of(cx, "view-text:/#1/body/notes/lines/l0");
    let (_, _, _, last_bottom) = box_of(cx, "view-text:/#1/body/notes/lines/l1");
    assert!(
        (area_height - (last_bottom - first_top)).abs() <= 1.0,
        "the area is {area_height} high, its content {}",
        last_bottom - first_top
    );
}

#[gpui::test]
fn another_session_of_the_same_view_starts_at_the_top_of_its_scroll_node(cx: &mut TestAppContext) {
    let (port, launcher, cx) = on_node(lines_view(true, 0), cx);
    let scroll = cx
        .debug_bounds("view-scroll:/log")
        .expect("the scroll node");
    wheel_at(scroll.center(), cx);
    let scrolled = box_of(cx, "view-scroll:/log").2 - first_line_top(cx, true);
    assert!(scrolled > 0.0, "the wheel scrolled the area");

    // The view closes and opens again as a session of its own.
    type_query(&launcher, "", cx);
    type_query(&launcher, "=", cx);
    port.deliver(
        2,
        update(2, 1, Some(validated(lines_view(true, 0))), None, None, 0),
    );
    settle_frames(cx);
    let again = box_of(cx, "view-scroll:/log").2 - first_line_top(cx, true);
    assert_eq!(again, 0.0, "the new session starts at the top");
}

// =========================================================
// Keys and windows with nothing to move to
// =========================================================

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
    for step in [Step::Left, Step::Right] {
        launcher.update(cx, |launcher, cx| {
            launcher.move_view_selection(step, stamp, cx)
        });
    }

    assert_eq!(selected(&launcher, cx), None);
    assert!(
        sends(&port.calls()).is_empty(),
        "a move to nowhere tells the view nothing"
    );
}

#[gpui::test]
fn a_select_of_a_place_the_window_does_not_hold_selects_it_at_the_place_the_tree_names(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    let stamp = stamp_of(&launcher, 0, cx);
    // The gadget names `l5000` and the tree centres its window on it, but
    // the node budget ends the window before the letter.
    port.deliver(
        1,
        view_update(
            1,
            2,
            Some(
                letters_under(
                    torchsnap_gadget_ui::window::WindowRequest {
                        count: 50,
                        select: Some("l5000".to_owned()),
                        node_budget: 10,
                        ..torchsnap_gadget_ui::window::WindowRequest::default()
                    },
                    None,
                )
                .0,
            ),
            vec![torchsnap_gadget_ui::Effect::Select("l5000".into())],
            Origin::User(stamp),
        ),
    );
    cx.run_until_parked();

    assert_eq!(selected(&launcher, cx), Some(item_stop("l5000")));
    let (index, position) = launcher.read_with(cx, |launcher, _| {
        let open = launcher.view.as_ref().expect("a view");
        (open.selected_index, open.selected_position)
    });
    assert_eq!(index, Some(5_000));
    assert_eq!(position, 5_000);
}

#[gpui::test]
fn a_list_the_gadget_sends_whole_or_a_room_without_places_asks_for_no_window(
    cx: &mut TestAppContext,
) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    let room = launcher.read_with(cx, |launcher, _| launcher.list_viewport_height());
    let places = |launcher: &Entity<Launcher>, room: f32, cx: &mut VisualTestContext| {
        launcher.update(cx, |launcher, _| {
            let open = launcher.view.as_mut().expect("a view");
            open.windowed_places(room)
                .map(|places| (places.held, places.total))
        })
    };
    assert_eq!(places(&launcher, room, cx), Some((0..50, 10_000)));
    assert_eq!(
        places(&launcher, 0.0, cx),
        None,
        "a room of no height shows no place"
    );
}

#[gpui::test]
fn a_window_is_short_only_against_the_places_the_shown_list_has(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_letters(&port, None, cx);
    let short =
        |launcher: &Entity<Launcher>, start: u32, count: u32, cx: &mut VisualTestContext| {
            launcher.read_with(cx, |launcher, _| {
                launcher
                    .view
                    .as_ref()
                    .expect("a view")
                    .came_short(start, count)
            })
        };
    assert!(!short(&launcher, 0, 50, cx), "the tree holds all 50");
    assert!(
        short(&launcher, 0, 60, cx),
        "ten places asked for are missing"
    );
    assert!(
        !short(&launcher, 9_990, 50, cx),
        "the list ends at place 9 999"
    );

    // A tree without a list holds no place to come short of.
    let note: ui::Node<String> = ui::text("Nothing to list").into();
    let note = Arc::new(
        note.validate_view_resolving(|message| Ok(message.clone()), &mut Icons::new(|_| None))
            .expect("a valid view")
            .value,
    );
    port.deliver(1, tree_update(1, 2, (note, false), 0));
    cx.run_until_parked();
    assert!(!short(&launcher, 0, 50, cx));
}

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
fn page_up_moves_the_selection_back_by_the_rows_the_room_holds(cx: &mut TestAppContext) {
    let port = calc();
    let (launcher, cx) = on_fruit(&port, false, cx);
    press(cx, "down down down");
    assert_eq!(selected(&launcher, cx), Some(item_stop("cherry")));

    press(cx, "pageup");

    assert_eq!(
        selected(&launcher, cx),
        Some(item_stop("apple")),
        "the test window's room holds one row above the selection"
    );
}
