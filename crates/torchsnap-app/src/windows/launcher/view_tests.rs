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
    Action, ActionSlot, EntryIcon, IconBytes, LauncherPort, PostAction, SearchHandle,
    SearchMessage, SearchSink, SourcedEntry, ViewEntry, ViewRefused, ViewSink,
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
    state: Mutex<PortState>,
}

#[derive(Default)]
struct PortState {
    calls: Vec<ViewCall>,
    searches: Vec<String>,
    sinks: HashMap<u64, ViewSink>,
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
        .validate_view_with(|message| Ok(message.clone()))
        .expect("a valid view")
        .value
        .map_icons(&mut |icon| match icon {
            Icon::HeroIcon(name) => Some(EntryIcon::HeroIcon(name)),
            _ => None,
        });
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
        answers_input,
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
        answers_input,
        entry,
        subscribes_selection: subscribes,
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
        launcher.view.as_mut().map(|open| open.stops().0)
    });
    assert_eq!(stops, Some(vec![inline_stop(), item_stop("banana")]));

    type_query(&launcher, "=zzz", cx);
    let stops = launcher.update(cx, |launcher, _| {
        launcher.view.as_mut().map(|open| open.stops().0)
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

fn field(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> String {
    launcher.read_with(cx, |launcher, cx| {
        launcher.input.read(cx).text().to_string()
    })
}

fn outcome(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> EscapeOutcome {
    launcher.read_with(cx, |launcher, _| launcher.escape_outcome())
}

fn escape(cx: &mut VisualTestContext) {
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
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
fn escape_on_a_search_prefix_list_clears_the_query_then_the_prefix_then_dismisses(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
    type_query(&launcher, ":smile", cx);

    escape(cx);
    assert_eq!(field(&launcher, cx), ":");
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
    assert_eq!(outcome(&launcher, cx), EscapeOutcome::Dismiss);
}

#[gpui::test]
fn escape_on_a_prefix_view_clears_the_text_after_the_prefix_then_the_prefix(
    cx: &mut TestAppContext,
) {
    let port = stack_port();
    let (launcher, cx) = launcher(&port, cx);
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
        EscapeOutcome::RemovePrefix,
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
    escape(cx);
    assert_eq!(field(&launcher, cx), "=");
    escape(cx);
    assert_eq!(field(&launcher, cx), "");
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
            reason: ViewEnd::Crashed,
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
