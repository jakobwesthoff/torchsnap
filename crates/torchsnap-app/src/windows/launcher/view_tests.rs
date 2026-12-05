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
use torchsnap_ui::assets::HeroIconAssets;

use super::super::Launcher;
use super::super::session::LauncherWindow;
use super::*;
use crate::models::launcher_session::LauncherSession;
use crate::ports::launcher::{
    ActionSlot, EntryIcon, IconBytes, LauncherPort, PostAction, SearchHandle, SearchMessage,
    SearchSink, ViewEntry, ViewRefused, ViewSink,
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
    state: Mutex<PortState>,
}

#[derive(Default)]
struct PortState {
    calls: Vec<ViewCall>,
    searches: Vec<String>,
    sinks: HashMap<u64, ViewSink>,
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
            state: Mutex::default(),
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

    fn open_view(
        &self,
        request: OpenViewRequest,
        sink: ViewSink,
    ) -> Result<ViewSession, ViewRefused> {
        if self.refuse_opens {
            return Err(ViewRefused::Closed);
        }
        let mut state = self.state();
        state.next_id += 1;
        let session = ViewSession {
            gadget: request.gadget.clone(),
            id: state.next_id,
        };
        state.calls.push(ViewCall::Open(request));
        state.sinks.insert(session.id, sink);
        Ok(session)
    }

    fn send(&self, session: &ViewSession, input: ViewInput, _: Option<UserStamp>) -> Option<u64> {
        let mut state = self.state();
        state.calls.push(ViewCall::Send(session.clone(), input));
        state.next_seq += 1;
        Some(state.next_seq)
    }

    fn activate(&self, _: &ViewSession, _: u64, _: &str, _: ActionSlot, _: UserStamp) -> bool {
        false
    }

    fn report_painted(&self, session: &ViewSession, version: u64) {
        self.state()
            .calls
            .push(ViewCall::Painted(session.clone(), version));
    }

    fn close(&self, session: &ViewSession) {
        self.state().calls.push(ViewCall::Close(session.clone()));
    }
}

// =========================================================
// Helpers
// =========================================================

fn launcher<'a>(
    port: &Arc<ViewPort>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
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
        node.validate_view_with(|message| Ok(message.clone()))
            .expect("a valid view")
            .value
            .map_icons(&mut |icon| match icon {
                Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
                _ => None,
            }),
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
        answers_input: true,
        entry: ViewEntry::Update,
        subscribes_selection: false,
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
        end_line(ViewEnd::Crashed, "Calculator", false).as_deref(),
        Some("Calculator: stopped working")
    );
    assert_eq!(
        end_line(ViewEnd::Crashed, "Calculator", true),
        None,
        "the notice says it"
    );
    assert_eq!(end_line(ViewEnd::Disabled, "Calculator", false), None);
    assert_eq!(
        end_line(ViewEnd::Failed, "Calculator", false).as_deref(),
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
            reason: ViewEnd::Failed,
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
