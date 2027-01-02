// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A launcher another program drives. Most tests open the launcher
//! through the registry, as the app does, and call what the control
//! channel calls.

use std::sync::Arc;

use futures::FutureExt as _;
use gpui::{Entity, TestAppContext, VisualTestContext, WindowHandle};
use torchsnap_base::settings::keys::ConfirmDestructive;
use torchsnap_gadget_manifest::EntryRef;
use torchsnap_platform::fake::Fake;
use torchsnap_ui_kit::Slot;

use super::super::view::inline_tests::answer;
use super::super::view::tests::{backend, entry, executed, open_launcher, type_query};
use super::*;
use crate::ports::launcher::{Action, ResultSource, SearchMessage};
use crate::test_support::hits;
use crate::test_support::ids::gid;
use crate::test_support::launcher::{FakeLauncher, results};
use crate::test_support::views::ViewCall;

// =========================================================
// Fixtures
// =========================================================

struct Rig {
    port: Arc<FakeLauncher>,
    window: WindowHandle<Launcher>,
    _platform: Fake,
}

/// An open launcher over `port` after the search for `query`.
fn rig(port: Arc<FakeLauncher>, query: &str, cx: &mut TestAppContext) -> Rig {
    let (window, platform) = open_launcher(port.clone(), cx);
    let (launcher, cx) = view(window, cx);
    type_query(&launcher, query, cx);
    Rig {
        port,
        window,
        _platform: platform,
    }
}

fn view(
    window: WindowHandle<Launcher>,
    cx: &TestAppContext,
) -> (Entity<Launcher>, &'static mut VisualTestContext) {
    let cx = VisualTestContext::from_window(window.into(), cx).into_mut();
    (window.root(cx).expect("the window is open"), cx)
}

impl Rig {
    fn read<T>(&self, cx: &TestAppContext, read: impl FnOnce(&Launcher) -> T) -> T {
        self.window
            .read_with(cx, |launcher, _| read(launcher))
            .expect("the launcher is open")
    }

    fn selected(&self, cx: &TestAppContext) -> usize {
        self.read(cx, |launcher| launcher.list.selected())
    }
}

/// A launcher with a gadget's view in place of the results.
fn with_a_view(cx: &mut TestAppContext) -> Rig {
    let port = FakeLauncher::default()
        .routing("things ", "test", "things")
        .opening_views();
    let rig = rig(Arc::new(port), "things ", cx);
    assert!(rig.read(cx, |launcher| launcher.view.is_some()));
    rig
}

/// Two rows, of which the first can be deleted, and "Confirm destructive
/// actions" is on.
fn asking(cx: &mut TestAppContext) -> Rig {
    let mut alpha = entry(0, "alpha", &[Slot::Primary]);
    alpha
        .actions
        .push(Action::unlabeled(Slot::Delete).destructive());
    let port = backend(vec![alpha, entry(1, "beta", &[Slot::Primary])]);
    let rig = rig(port, "a", cx);
    cx.update(|cx| {
        let settings = lifecycle::services(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set::<ConfirmDestructive>(true, cx);
        });
    });
    rig
}

/// Two rows whose titles hold an "a".
fn two_rows() -> Arc<FakeLauncher> {
    backend(vec![
        entry(0, "alpha", &[Slot::Primary, Slot::Secondary]),
        entry(1, "beta", &[Slot::Primary]),
    ])
}

fn press(chord: &str, cx: &mut TestAppContext) -> Result<(), ControlError> {
    let pressed = cx.update(|cx| press_key(chord, cx));
    cx.run_until_parked();
    pressed
}

/// The reason `result` was refused for.
fn reason<T: std::fmt::Debug>(result: Result<T, ControlError>) -> String {
    let error = result.expect_err("it is refused");
    assert_eq!(error.code(), -1, "{error:?}");
    error.message().to_owned()
}

// =========================================================
// Pressing a key
// =========================================================

#[gpui::test]
fn a_letter_goes_into_the_search_field(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "alph", cx);

    press("a", cx).expect("presses");

    assert_eq!(rig.read(cx, |launcher| launcher.query.clone()), "alpha");
}

#[gpui::test]
fn an_arrow_moves_the_selection_and_return_runs_the_row(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    press("down", cx).expect("presses");
    press("enter", cx).expect("presses");

    assert_eq!(executed(&rig.port), [("beta".to_owned(), Slot::Primary)]);
}

#[gpui::test]
fn a_chord_runs_the_slot_it_belongs_to(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    press("cmd-enter", cx).expect("presses");

    assert_eq!(executed(&rig.port), [("alpha".to_owned(), Slot::Secondary)]);
}

#[gpui::test]
fn escape_on_an_empty_query_closes_the_launcher(cx: &mut TestAppContext) {
    let _rig = rig(two_rows(), "", cx);

    press("escape", cx).expect("presses");

    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_key_reaches_an_open_view(cx: &mut TestAppContext) {
    let rig = with_a_view(cx);
    rig.port.calls();

    press("x", cx).expect("presses");

    let calls = rig.port.calls();
    assert!(
        calls.iter().any(|call| matches!(call, ViewCall::Send(..))),
        "{calls:?}"
    );
}

#[gpui::test]
fn return_presses_a_focused_button(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "", cx);
    rig.window
        .update(cx, |launcher, _, cx| {
            launcher.session.update(cx, |session, cx| {
                session.set_settings_recovery("/profile/settings.json.broken".into(), cx);
            });
        })
        .expect("the launcher is open");
    cx.run_until_parked();
    assert_eq!(rig.read(cx, |launcher| launcher.notices.len()), 1);

    // Tab walks from the field to the notice's buttons, the last of which
    // dismisses it.
    press("shift-tab", cx).expect("presses");
    press("enter", cx).expect("presses");

    assert_eq!(rig.read(cx, |launcher| launcher.notices.len()), 0);
}

#[gpui::test]
fn a_key_without_a_name_is_refused_and_types_nothing(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    for chord in ["entr", "cmd-entr", "a-b", "cmd-", ""] {
        assert_eq!(reason(press(chord, cx)), "no key has this name", "{chord}");
    }

    assert_eq!(rig.read(cx, |launcher| launcher.query.clone()), "a");
    assert_eq!(executed(&rig.port), []);
}

#[gpui::test]
fn a_key_finds_no_launcher_that_is_hidden(cx: &mut TestAppContext) {
    let _rig = rig(two_rows(), "a", cx);
    cx.update(lifecycle::hide);

    assert_eq!(reason(press("enter", cx)), "the launcher is not open");
}

#[test]
fn every_kind_of_key_has_a_name() {
    for chord in [
        "a",
        "A",
        "ß",
        "1",
        "-",
        "cmd--",
        "space",
        "enter",
        "tab",
        "escape",
        "backspace",
        "f12",
        "pagedown",
        "shift-tab",
        "cmd-,",
        "secondary-enter",
    ] {
        assert!(keystroke(chord).is_some(), "{chord}");
    }
}

// =========================================================
// Selecting an entry
// =========================================================

fn row(gadget: &str, item: &str) -> EntryTarget {
    EntryTarget::Row(EntryRef::new(gid(gadget), item.into()))
}

fn inline(gadget: &str, key: &str) -> EntryTarget {
    EntryTarget::Inline {
        owner: gid(gadget),
        key: key.to_owned(),
    }
}

fn select_in(target: &EntryTarget, cx: &mut TestAppContext) -> Result<(), ControlError> {
    let selected = cx.update(|cx| select(target, cx));
    cx.run_until_parked();
    selected
}

/// The search for "a" found the rows "alpha" and "beta" and an inline view
/// of the calculator keyed "alpha", as the first row is.
fn with_an_inline_view(cx: &mut TestAppContext) -> Rig {
    let port = FakeLauncher::default().answering(|query| {
        let mut messages = Vec::new();
        if !query.is_empty() {
            messages.push(results(
                "test",
                vec![
                    entry(0, "alpha", &[Slot::Primary]),
                    entry(1, "beta", &[Slot::Primary]),
                ],
            ));
            messages.push(SearchMessage::Inline(Some(Box::new(answer(
                "alpha",
                1,
                &[Slot::Primary],
            )))));
        }
        messages.push(SearchMessage::Done);
        messages
    });
    rig(Arc::new(port), "a", cx)
}

#[gpui::test]
fn a_selected_row_is_the_one_return_runs(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);

    select_in(&row("test", "beta"), cx).expect("selects");

    assert_eq!(rig.selected(cx), 1);
    press("enter", cx).expect("presses");
    assert_eq!(executed(&rig.port), [("beta".to_owned(), Slot::Primary)]);
}

#[gpui::test]
fn a_row_and_the_inline_view_of_one_name_are_told_apart(cx: &mut TestAppContext) {
    let rig = with_an_inline_view(cx);
    let stop = |rig: &Rig, cx: &TestAppContext| rig.read(cx, |launcher| launcher.stop);
    assert_eq!(stop(&rig, cx), Stop::Inline);

    select_in(&row("test", "alpha"), cx).expect("selects the row");
    assert_eq!(stop(&rig, cx), Stop::Row);

    select_in(&inline("calculator", "alpha"), cx).expect("selects the view");
    assert_eq!(stop(&rig, cx), Stop::Inline);
}

#[gpui::test]
fn a_selected_row_stays_selected_when_a_better_one_arrives(cx: &mut TestAppContext) {
    let port = Arc::new(FakeLauncher::default().holding_searches());
    let rig = rig(port, "a", cx);
    let rows = |titles: &[&str]| {
        let rows = titles.iter().enumerate();
        results(
            "test",
            rows.map(|(at, title)| entry(at, title, &[Slot::Primary]))
                .collect(),
        )
    };
    rig.port.send(rows(&["alpha", "beta"]));
    cx.run_until_parked();

    select_in(&row("test", "beta"), cx).expect("selects");
    rig.port.send(rows(&["aardvark", "alpha", "beta"]));
    cx.run_until_parked();

    assert_eq!(rig.selected(cx), 2);
}

/// Who selects a row chose it as it reads now, as with an arrow key.
#[gpui::test]
fn return_runs_a_row_selected_after_it_changed(cx: &mut TestAppContext) {
    let port = Arc::new(FakeLauncher::default().holding_searches());
    let rig = rig(port, "a", cx);
    rig.port
        .send(results("test", vec![entry(0, "alpha", &[Slot::Primary])]));
    cx.run_until_parked();
    rig.port.send(SearchMessage::Refreshed {
        source: ResultSource::Gadget { id: gid("test") },
        entries: hits::answered(vec![entry(0, "aardvark", &[Slot::Primary])]),
    });
    cx.run_until_parked();

    select_in(&row("test", "aardvark"), cx).expect("selects");
    press("enter", cx).expect("presses");

    assert_eq!(
        executed(&rig.port),
        [("aardvark".to_owned(), Slot::Primary)]
    );
}

#[gpui::test]
fn an_inline_view_that_arrives_late_leaves_the_selected_row(cx: &mut TestAppContext) {
    let port = Arc::new(FakeLauncher::default().holding_searches());
    let rig = rig(port, "a", cx);
    rig.port
        .send(results("test", vec![entry(0, "alpha", &[Slot::Primary])]));
    cx.run_until_parked();

    select_in(&row("test", "alpha"), cx).expect("selects");
    let late = answer("result", 1, &[Slot::Primary]);
    rig.port.send(SearchMessage::Inline(Some(Box::new(late))));
    cx.run_until_parked();

    assert!(rig.read(cx, |launcher| launcher.live_inline().is_some()));
    assert_eq!(rig.read(cx, |launcher| launcher.stop), Stop::Row);
}

#[gpui::test]
fn only_what_the_launcher_lists_can_be_selected(cx: &mut TestAppContext) {
    let rig = with_an_inline_view(cx);

    for target in [
        row("test", "gone"),
        row("other", "alpha"),
        inline("calculator", "gone"),
        inline("test", "alpha"),
    ] {
        let refused = reason(select_in(&target, cx));
        assert_eq!(refused, "it is not in the launcher", "{target:?}");
    }

    assert_eq!(rig.read(cx, |launcher| launcher.stop), Stop::Inline);
}

/// The inline view of the query before stays on screen until the search
/// answers, and the user can't select it then either.
#[gpui::test]
fn an_inline_view_of_the_query_before_cannot_be_selected(cx: &mut TestAppContext) {
    let port = Arc::new(FakeLauncher::default().holding_searches());
    let rig = rig(port, "a", cx);
    let view = answer("alpha", 1, &[Slot::Primary]);
    rig.port.send(SearchMessage::Inline(Some(Box::new(view))));
    cx.run_until_parked();

    press("b", cx).expect("presses");

    let refused = reason(select_in(&inline("calculator", "alpha"), cx));
    assert_eq!(refused, "it is not in the launcher");
}

#[gpui::test]
fn nothing_is_selected_in_a_hidden_launcher(cx: &mut TestAppContext) {
    let _rig = rig(two_rows(), "a", cx);
    cx.update(lifecycle::hide);

    let refused = reason(select_in(&row("test", "beta"), cx));
    assert_eq!(refused, "the launcher is not open");
}

#[gpui::test]
fn nothing_is_selected_behind_an_open_view(cx: &mut TestAppContext) {
    let _rig = with_a_view(cx);

    let refused = reason(select_in(&row("test", "beta"), cx));
    assert_eq!(refused, "a gadget's view is open");
}

#[gpui::test]
fn the_selection_stays_while_a_question_waits(cx: &mut TestAppContext) {
    let rig = asking(cx);
    press("cmd-backspace", cx).expect("presses");
    assert!(rig.read(cx, |launcher| launcher.confirm.is_some()));

    let refused = reason(select_in(&row("test", "beta"), cx));

    assert_eq!(refused, "a question waits for its answer");
    assert_eq!(rig.selected(cx), 0);
}

// =========================================================
// Running an action
// =========================================================

fn run_in(
    target: &EntryTarget,
    slot: &str,
    cx: &mut TestAppContext,
) -> Result<RunReport, ControlError> {
    let run = cx.update(|cx| run(target, slot, cx));
    cx.run_until_parked();
    run.now_or_never().expect("the run is over")
}

#[gpui::test]
fn a_run_reports_what_became_of_the_action(cx: &mut TestAppContext) {
    // The start of a row's id says what its action comes to.
    let titles = ["staying", "view", "failing"];
    let rows = titles.iter().enumerate();
    let port = backend(
        rows.map(|(at, title)| entry(at, title, &[Slot::Primary]))
            .collect(),
    );
    let _rig = rig(port, "i", cx);

    for (item, report) in [
        ("staying", RunReport::KeptOpen),
        (
            "failing",
            RunReport::Failed {
                message: "boom".to_owned(),
            },
        ),
        (
            "view",
            RunReport::OpenView {
                view: "things".to_owned(),
            },
        ),
    ] {
        assert_eq!(
            run_in(&row("test", item), "primary", cx).expect("runs"),
            report
        );
    }
}

#[gpui::test]
fn a_run_that_closes_the_launcher_reports_it_closed(cx: &mut TestAppContext) {
    let port = backend(vec![entry(0, "dismissing", &[Slot::Primary])]);
    let _rig = rig(port, "dismissing", cx);

    let report = run_in(&row("test", "dismissing"), "primary", cx).expect("runs");

    assert_eq!(report, RunReport::Dismissed);
    assert!(!cx.update(|cx| lifecycle::is_visible(cx)));
}

#[gpui::test]
fn a_run_takes_the_named_row_and_slot_and_leaves_the_selection(cx: &mut TestAppContext) {
    let rig = rig(two_rows(), "a", cx);
    select_in(&row("test", "beta"), cx).expect("selects");

    run_in(&row("test", "alpha"), "secondary", cx).expect("runs");

    assert_eq!(executed(&rig.port), [("alpha".to_owned(), Slot::Secondary)]);
    assert_eq!(rig.selected(cx), 1);
}

#[gpui::test]
fn a_run_of_the_inline_view_runs_the_view_and_not_the_row_of_that_name(cx: &mut TestAppContext) {
    let rig = with_an_inline_view(cx);

    run_in(&inline("calculator", "alpha"), "primary", cx).expect("runs");

    assert_eq!(
        rig.port.inline_actions(),
        [(
            "calculator".to_owned(),
            "alpha".to_owned(),
            1,
            Slot::Primary
        )]
    );
    assert_eq!(executed(&rig.port), []);
}

#[gpui::test]
fn a_run_that_cannot_start_says_why(cx: &mut TestAppContext) {
    let rig = with_an_inline_view(cx);

    for (target, slot, why) in [
        (row("test", "gone"), "primary", "it is not in the launcher"),
        (
            inline("calculator", "gone"),
            "primary",
            "it is not in the launcher",
        ),
        (
            row("test", "alpha"),
            "copy",
            "it has no action in the slot 'copy'",
        ),
        (row("test", "alpha"), "first", "no slot is called 'first'"),
    ] {
        assert_eq!(reason(run_in(&target, slot, cx)), why, "{target:?}");
    }

    assert_eq!(executed(&rig.port), []);
    assert_eq!(rig.port.inline_actions(), []);
}

/// The launcher still lists the row, and the host has dropped it.
#[gpui::test]
fn a_run_of_a_row_the_host_no_longer_has_says_it_is_gone(cx: &mut TestAppContext) {
    let port = FakeLauncher::default()
        .listing(vec![entry(0, "alpha", &[Slot::Primary])])
        .executing(|_| Ok(ActionAnswer::NothingRan(NothingRan::Gone)));
    let _rig = rig(Arc::new(port), "a", cx);

    let refused = reason(run_in(&row("test", "alpha"), "primary", cx));
    assert_eq!(refused, "it is not in the launcher");
}

#[gpui::test]
fn nothing_runs_in_a_hidden_launcher_or_behind_an_open_view(cx: &mut TestAppContext) {
    let rig = with_a_view(cx);
    let behind = reason(run_in(&row("test", "alpha"), "primary", cx));
    cx.update(lifecycle::hide);
    let hidden = reason(run_in(&row("test", "alpha"), "primary", cx));

    assert_eq!(behind, "a gadget's view is open");
    assert_eq!(hidden, "the launcher is not open");
    assert_eq!(executed(&rig.port), []);
}

/// A press of Return is held back then, as the user may have meant the row
/// that stood there before.
#[gpui::test]
fn a_row_that_changed_just_now_runs(cx: &mut TestAppContext) {
    let port = Arc::new(FakeLauncher::default().holding_searches());
    let rig = rig(port, "a", cx);
    rig.port
        .send(results("test", vec![entry(0, "alpha", &[Slot::Primary])]));
    cx.run_until_parked();
    rig.port.send(SearchMessage::Refreshed {
        source: ResultSource::Gadget { id: gid("test") },
        entries: hits::answered(vec![entry(0, "aardvark", &[Slot::Primary])]),
    });
    cx.run_until_parked();
    press("enter", cx).expect("presses");
    assert_eq!(executed(&rig.port), [], "the press is held back");

    run_in(&row("test", "aardvark"), "primary", cx).expect("runs");

    assert_eq!(
        executed(&rig.port),
        [("aardvark".to_owned(), Slot::Primary)]
    );
}

#[gpui::test]
fn a_destructive_action_waits_for_the_answer_of_a_key(cx: &mut TestAppContext) {
    let rig = asking(cx);

    let asked = run_in(&row("test", "alpha"), "delete", cx).expect("asks");
    let second = reason(run_in(&row("test", "beta"), "primary", cx));
    assert_eq!(asked, RunReport::WaitsForConfirmation);
    assert_eq!(second, "a question waits for its answer");
    assert_eq!(executed(&rig.port), []);

    press("enter", cx).expect("presses");
    assert_eq!(executed(&rig.port), [("alpha".to_owned(), Slot::Delete)]);
}

/// Both requests come before the launcher draws the question, whose buttons
/// have no focus until then.
#[gpui::test]
fn a_key_right_behind_the_run_answers_its_question(cx: &mut TestAppContext) {
    let rig = asking(cx);

    cx.update(|cx| {
        run(&row("test", "alpha"), "delete", cx).detach();
        press_key("enter", cx).expect("presses");
    });
    cx.run_until_parked();

    assert_eq!(executed(&rig.port), [("alpha".to_owned(), Slot::Delete)]);
}
