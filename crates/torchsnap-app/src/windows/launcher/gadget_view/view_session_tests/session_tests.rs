// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! When a view's session opens, is fed, shows as busy, fails and ends.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::Launcher;
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use std::time::{Duration, Instant};
use torchsnap_ui_kit::Primitive;

// =========================================================
// Helpers
// =========================================================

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
// Opening, feeding and closing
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
    let port = Arc::new(FakeLauncher::default().routing("=", "calculator", "calc"));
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

// =========================================================
// Busy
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
// Refused trees, failed calls, ended sessions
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
fn an_ended_session_says_what_happened_unless_the_user_did_it() {
    assert_eq!(
        end_line(EndReason::Crashed, "Calculator").as_deref(),
        Some("Calculator stopped working")
    );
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
    assert_eq!(
        port.calls(),
        [ViewCall::Close(session(1))],
        "the ended session's handle is let go, and no view opens"
    );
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
// Hiding ends the view's session
// =========================================================

/// The calculator's `=` view in a shown launcher behind a port that, as the
/// host does, refuses a second live session.
fn shown_calc(
    cx: &mut TestAppContext,
) -> (
    Arc<FakeLauncher>,
    gpui::WindowHandle<Launcher>,
    torchsnap_platform::fake::Fake,
) {
    let port = Arc::new(
        FakeLauncher::default()
            .opening_views()
            .routing("=", "calculator", "calc")
            .with_one_live_session(),
    );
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

    cx.update(lifecycle::dismiss);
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
        .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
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

    cx.update(lifecycle::hide);
    window.run_until_parked();
    assert_eq!(closes_of(&port.calls()), 0);
    cx.update(lifecycle::show);
    cx.run_until_parked();
    let calls = port.calls();
    assert_eq!(closes_of(&calls), 1, "{calls:?}");
    assert_eq!(calls[0], ViewCall::Close(session(1)), "{calls:?}");

    // The removed window's release finds no view left to close.
    cx.executor()
        .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert_eq!(closes_of(&port.calls()), 0);
}

#[gpui::test]
fn a_dismissed_view_opens_again_on_the_next_show(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=", &mut window);

    cx.update(lifecycle::dismiss);
    cx.executor()
        .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    cx.update(lifecycle::show);
    cx.run_until_parked();
    port.calls();
    let handle = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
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

    cx.update(lifecycle::hide);
    cx.executor()
        .advance_clock(crate::windows::launcher::window::FADE_OUT_DURATION * 2);
    cx.run_until_parked();
    assert!(port.calls().contains(&ViewCall::Close(session(1))));
    cx.update(lifecycle::show);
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

    cx.update(lifecycle::hide);
    window.run_until_parked();
    cx.update(lifecycle::show);
    cx.run_until_parked();

    let calls = port.calls();
    assert_eq!(closes_of(&calls), 1, "{calls:?}");
    assert_eq!(opened_query(&calls), [("calc".into(), "2".into())]);
    let replacement = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
    assert_ne!(replacement, handle, "the fading window came back");
    let mut window = VisualTestContext::from_window(replacement.into(), cx);
    let launcher = replacement.root(&mut window).expect("the root view");
    assert_eq!(field(&launcher, &mut window), "=2");
    assert!(launcher.read_with(&window, |launcher, _| {
        launcher
            .view
            .as_ref()
            .is_some_and(|open| open.session.id() == SessionId(2))
    }));
}

#[gpui::test]
fn a_dismissed_view_shown_within_the_fade_opens_a_new_empty_launcher(cx: &mut TestAppContext) {
    let (port, handle, _fake) = shown_calc(cx);
    let mut window = VisualTestContext::from_window(handle.into(), cx);
    let launcher = handle.root(&mut window).expect("the root view");
    type_query(&launcher, "=2", &mut window);
    port.calls();

    cx.update(lifecycle::dismiss);
    window.run_until_parked();
    cx.update(lifecycle::show);
    cx.run_until_parked();

    assert_eq!(port.calls(), [ViewCall::Close(session(1))]);
    let replacement = cx.update(|cx| lifecycle::launcher_window(cx).expect("the window is open"));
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
    crate::logging::view_trace::read(None)
        .expect("reads")
        .events
}

#[gpui::test]
fn an_open_and_a_query_record_their_steps_in_order(cx: &mut TestAppContext) {
    use crate::logging::view_trace::Step;
    crate::logging::view_trace::set_enabled(true);

    drive_an_open_and_a_query(cx);
    let events = recorded();
    crate::logging::view_trace::set_enabled(false);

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
    crate::logging::view_trace::set_enabled(false);

    drive_an_open_and_a_query(cx);

    assert!(recorded().is_empty());
    assert_eq!(
        crate::logging::view_trace::read(None).expect("reads").next,
        0
    );
}
