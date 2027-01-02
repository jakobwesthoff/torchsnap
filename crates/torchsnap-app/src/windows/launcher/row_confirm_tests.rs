// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A result row's destructive action asks first, as a view's does, while
//! the user has "Confirm destructive actions" on.

use crate::ports::launcher::ResultSource;
use crate::test_support::hits;
use crate::test_support::ids::gid;
use crate::test_support::launcher::FakeLauncher;
use gpui::{TestAppContext, VisualTestContext};
use torchsnap_ui_kit::Slot;

use super::tests::{
    backend, entry, executed, held_searches, launcher, launcher_with_rows, send, type_query,
};
use super::*;
use crate::ports::launcher::{Action, ActionAnswer, NothingRan};
use crate::windows::launcher::CHANGE_DELAY;
use crate::windows::launcher::run_action::RunOutcome;
use futures::FutureExt as _;

// =========================================================
// Fixtures
// =========================================================

/// The row of "Empty Trash" as the system commands list it: Return empties
/// the trash, which cannot be undone.
fn empty_trash() -> SourcedEntry {
    let mut row = entry(0, "Empty Trash", &[]);
    row.actions = vec![Action::labeled(Slot::Primary, "Empty").destructive()];
    row
}

/// A note whose Cmd+Backspace deletes it for good.
fn note(index: usize, title: &str) -> SourcedEntry {
    let mut row = entry(index, title, &[Slot::Primary]);
    row.actions
        .push(Action::unlabeled(Slot::Delete).destructive());
    row
}

fn set_confirm_destructive(launcher: &Entity<Launcher>, on: bool, cx: &mut VisualTestContext) {
    launcher.update(cx, |_, cx| {
        let settings = lifecycle::services(cx).settings.clone();
        settings.update(cx, |settings, cx| {
            settings.set::<setting_keys::ConfirmDestructive>(on, cx);
        });
    });
}

/// A launcher showing the rows `backend` finds for `query`, confirmations
/// turned on.
fn asking_launcher<'a>(
    backend: &Arc<FakeLauncher>,
    query: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher(backend.clone(), cx);
    set_confirm_destructive(&launcher, true, cx);
    type_query(&launcher, query, cx);
    (launcher, cx)
}

fn waiting(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.read_with(cx, |launcher, _| launcher.confirm.is_some())
}

fn question(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> Option<String> {
    launcher.read_with(cx, |launcher, _| {
        launcher
            .confirm
            .as_ref()
            .map(|waiting| waiting.question.question())
    })
}

fn field_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, cx| {
        launcher.input.focus_handle(cx).is_focused(window)
    })
}

/// Whether the confirmation's buttons have the focus with the action's
/// selected.
fn action_focused(launcher: &Entity<Launcher>, cx: &mut VisualTestContext) -> bool {
    launcher.update_in(cx, |launcher, window, _| {
        launcher.confirm.as_ref().is_some_and(|waiting| {
            waiting.keys.focused(window)
                && waiting.keys.selected() == Some(confirm::Answer::Confirm)
        })
    })
}

/// Presses `keys` and draws the frames a focus move asks for.
fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    draw(cx);
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// Presses and releases `key`. GPUI turns Return and Space into a focused
/// button's click on the release.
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

// =========================================================
// Asking
// =========================================================

#[gpui::test]
fn with_confirmations_off_a_destructive_row_runs_at_once(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "Empty", cx);

    press(cx, "enter");

    assert_eq!(
        executed(&backend),
        [("Empty Trash".to_owned(), Slot::Primary)]
    );
    assert!(!waiting(&launcher, cx));
}

#[gpui::test]
fn return_on_empty_trash_asks_first_with_focus_on_the_action(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);

    press(cx, "enter");

    assert!(executed(&backend).is_empty(), "nothing runs yet");
    assert_eq!(question(&launcher, cx).as_deref(), Some("Empty Trash?"));
    assert!(action_focused(&launcher, cx));
}

/// What a gadget still asks for from before the question carries an older
/// number then, and the launcher drops it.
#[gpui::test]
fn the_press_that_opens_the_question_is_an_interaction(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);
    let before = cx.update(|_, cx| lifecycle::interaction(cx).current());

    press(cx, "enter");

    assert!(waiting(&launcher, cx));
    assert!(cx.update(|_, cx| lifecycle::interaction(cx).current()) > before);
}

#[gpui::test]
fn cmd_backspace_on_a_note_asks_with_the_slots_label(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);

    press(cx, "cmd-backspace");

    assert!(executed(&backend).is_empty());
    assert_eq!(question(&launcher, cx).as_deref(), Some("Delete: alpha?"));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.query.clone()),
        "alpha",
        "the key went to the question, not the field"
    );
}

#[gpui::test]
fn the_action_button_runs_the_rows_slot_and_focus_goes_back_to_the_field(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);
    press(cx, "enter");

    press_and_release(cx, "enter");

    assert_eq!(
        executed(&backend),
        [("Empty Trash".to_owned(), Slot::Primary)]
    );
    assert!(!waiting(&launcher, cx));
    draw(cx);
    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn a_held_return_that_asked_does_not_also_answer(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);

    // One Return held down: its press asks, the platform repeats it onto
    // the focused action, then it comes up.
    let enter = gpui::Keystroke::parse("enter").expect("a valid key");
    for is_held in [false, true, true, true] {
        cx.simulate_event(gpui::KeyDownEvent {
            keystroke: enter.clone(),
            is_held,
            prefer_character_input: false,
        });
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    cx.simulate_event(gpui::KeyUpEvent { keystroke: enter });
    cx.run_until_parked();

    assert!(waiting(&launcher, cx), "the question is still open");
    assert!(
        executed(&backend).is_empty(),
        "the held key emptied the trash"
    );
}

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

#[gpui::test]
fn a_held_space_presses_neither_button_and_a_fresh_space_does(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);
    press(cx, "enter");
    assert!(action_focused(&launcher, cx));

    repeat_and_release(cx, "space", 3);
    assert!(waiting(&launcher, cx), "a repeat answered the question");
    assert!(executed(&backend).is_empty());

    press_and_release(cx, "space");
    assert_eq!(
        executed(&backend),
        [("Empty Trash".to_owned(), Slot::Primary)]
    );
}

/// With confirmations off, a held Cmd+Backspace
/// deleted on every repeat.
#[gpui::test]
fn with_confirmations_off_a_held_cmd_backspace_deletes_one_row(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha"), note(1, "alpine")]);
    let (launcher, cx) = launcher(backend.clone(), cx);
    type_query(&launcher, "alp", cx);

    press(cx, "cmd-backspace");
    repeat_and_release(cx, "cmd-backspace", 3);

    assert_eq!(executed(&backend), [("alpha".to_owned(), Slot::Delete)]);
    assert!(!waiting(&launcher, cx));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.query.clone()),
        "alp",
        "a repeat went to the field"
    );

    press_and_release(cx, "cmd-backspace");
    assert_eq!(
        executed(&backend),
        [("alpha".to_owned(), Slot::Delete)],
        "the next press deletes again"
    );
}

/// The question's buttons take Return with any modifier, so a held
/// Cmd+Return that asked must not answer either.
#[gpui::test]
fn a_held_cmd_return_that_asked_does_not_also_answer(cx: &mut TestAppContext) {
    let mut shredder = entry(0, "Shredder", &[Slot::Primary]);
    shredder
        .actions
        .push(Action::labeled(Slot::Secondary, "Shred").destructive());
    let backend = backend(vec![shredder]);
    let (launcher, cx) = asking_launcher(&backend, "Shred", cx);

    press(cx, "cmd-enter");
    assert_eq!(question(&launcher, cx).as_deref(), Some("Shred: Shredder?"));
    repeat_and_release(cx, "cmd-enter", 3);

    assert!(waiting(&launcher, cx), "a repeat answered the question");
    assert!(executed(&backend).is_empty());
}

/// With confirmations on, the held Cmd+Backspace asks once; its repeats
/// neither answer nor ask again.
#[gpui::test]
fn a_held_cmd_backspace_asks_once(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);

    press(cx, "cmd-backspace");
    repeat_and_release(cx, "cmd-backspace", 3);

    assert!(waiting(&launcher, cx));
    assert!(executed(&backend).is_empty());
    assert_eq!(question(&launcher, cx).as_deref(), Some("Delete: alpha?"));
}

#[gpui::test]
fn while_a_rows_question_waits_the_footer_names_only_escapes_cancel(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);
    press(cx, "cmd-backspace");

    let footer = launcher.read_with(cx, |launcher, _| {
        launcher.footer_state(gpui::OperatingSystem::Mac)
    });

    assert_eq!(footer.primary, None);
    let labels: Vec<&str> = footer
        .hints
        .iter()
        .map(|hint| hint.label.as_ref())
        .collect();
    assert_eq!(labels, ["Cancel"]);
}

#[gpui::test]
fn escape_cancels_a_rows_question_and_keeps_the_query(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);
    press(cx, "enter");

    press(cx, "escape");

    assert!(!waiting(&launcher, cx));
    assert!(executed(&backend).is_empty());
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.query.clone()),
        "Empty"
    );
    assert!(field_focused(&launcher, cx));
}

#[gpui::test]
fn a_click_on_a_row_under_the_question_runs_nothing(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha"), note(1, "alphabet")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);
    press(cx, "cmd-backspace");
    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");

    // The second row, below the search row and the first one.
    cx.simulate_click(
        card.origin + gpui::point(gpui::px(80.), gpui::px(150.)),
        gpui::Modifiers::none(),
    );
    cx.run_until_parked();

    assert!(executed(&backend).is_empty());
    assert!(waiting(&launcher, cx));
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.list.selected()),
        0,
        "the pointer moved the selection under the question"
    );
    assert!(!field_focused(&launcher, cx), "the click reached the field");
    assert!(action_focused(&launcher, cx));
}

/// Runs `slot` of `row` as a click on a frame that drew it does, and
/// answers with what became of it.
fn click_row(
    launcher: &Entity<Launcher>,
    row: &SourcedEntry,
    slot: Slot,
    cx: &mut VisualTestContext,
) -> RunOutcome {
    let target = Runnable::row(row);
    let run = launcher.update_in(cx, |launcher, window, cx| {
        launcher.run(target, slot, window, cx)
    });
    cx.run_until_parked();
    run.now_or_never().expect("the run is over")
}

const GONE: RunOutcome = RunOutcome::Answered(ActionAnswer::NothingRan(NothingRan::Gone));

#[gpui::test]
fn a_click_on_a_row_that_is_gone_runs_nothing(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);

    let outcome = click_row(&launcher, &note(3, "drawn before"), Slot::Delete, cx);

    assert_eq!(outcome, GONE);
    assert!(executed(&backend).is_empty(), "a row that is gone ran");
    assert!(!waiting(&launcher, cx));
}

#[gpui::test]
fn a_click_on_a_row_drawn_before_it_changed_runs_nothing(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);
    // The frame drew alpha before its Delete became destructive.
    let drawn = entry(0, "alpha", &[Slot::Primary, Slot::Delete]);

    let outcome = click_row(&launcher, &drawn, Slot::Delete, cx);

    assert_eq!(outcome, GONE);
    assert!(
        executed(&backend).is_empty(),
        "the click ran the changed row without asking"
    );
    assert!(!waiting(&launcher, cx));
}

#[gpui::test]
fn a_slot_without_an_action_runs_nothing(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);

    let outcome = click_row(&launcher, &empty_trash(), Slot::Delete, cx);

    let empty = ActionAnswer::NothingRan(NothingRan::EmptySlot);
    assert_eq!(outcome, RunOutcome::Answered(empty));
    assert!(executed(&backend).is_empty());
}

#[gpui::test]
fn a_destructive_action_says_that_it_asked_and_then_that_it_waits(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);

    let first = click_row(&launcher, &note(0, "alpha"), Slot::Delete, cx);
    let second = click_row(&launcher, &note(0, "alpha"), Slot::Primary, cx);

    assert_eq!(first, RunOutcome::AskedFirst);
    assert_eq!(second, RunOutcome::ConfirmationWaits);
    assert!(executed(&backend).is_empty());
}

#[gpui::test]
fn a_row_that_changed_just_now_says_so_and_runs_nothing(cx: &mut TestAppContext) {
    let port = held_searches();
    let (launcher, cx) = held_notes(&port, cx);
    let changed = entry(0, "alpha", &[Slot::Primary]);
    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(vec![changed.clone(), note(1, "beta")]),
        },
        cx,
    );

    launcher.update_in(cx, |launcher, window, cx| {
        launcher.run_on_press(Runnable::row(&changed), Slot::Primary, window, cx);
    });
    cx.run_until_parked();

    assert_eq!(port.executed().len(), 0);
    assert_eq!(
        launcher.read_with(cx, |launcher, _| launcher.footer_text()),
        Some(CHANGED_NOTICE.to_owned())
    );
}

#[gpui::test]
fn a_one_row_list_leaves_room_for_the_question(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (_launcher, cx) = asking_launcher(&backend, "Empty", cx);

    press(cx, "enter");

    let card = cx.debug_bounds("launcher-card").expect("the card is drawn");
    let dialog = cx
        .debug_bounds(torchsnap_ui::primitive::OVERLAY_DIALOG_SELECTOR)
        .expect("the dialog is drawn");
    assert!(
        dialog.top() >= card.top() && dialog.bottom() <= card.bottom(),
        "the dialog {dialog:?} spills out of the card {card:?}"
    );
}

// =========================================================
// Ending unanswered
// =========================================================

#[gpui::test]
fn a_new_query_ends_a_rows_question_unanswered(cx: &mut TestAppContext) {
    let backend = backend(vec![note(0, "alpha"), note(1, "beta")]);
    let (launcher, cx) = asking_launcher(&backend, "alpha", cx);
    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));

    type_query(&launcher, "beta", cx);

    assert!(!waiting(&launcher, cx));
    assert!(executed(&backend).is_empty());
}

#[gpui::test]
fn the_hide_ends_a_rows_question_unanswered(cx: &mut TestAppContext) {
    let backend = backend(vec![empty_trash()]);
    let (launcher, cx) = asking_launcher(&backend, "Empty", cx);
    press(cx, "enter");

    launcher.update_in(cx, |launcher, window, cx| launcher.reset(window, cx));
    cx.run_until_parked();

    assert!(!waiting(&launcher, cx));
    assert!(executed(&backend).is_empty());
}

/// A launcher over held searches, showing the notes `alpha` and `beta`
/// for "a" with `alpha` selected, confirmations turned on.
fn held_notes<'a>(
    port: &Arc<FakeLauncher>,
    cx: &'a mut TestAppContext,
) -> (Entity<Launcher>, &'a mut VisualTestContext) {
    let (launcher, cx) = launcher_with_rows(port, cx);
    set_confirm_destructive(&launcher, true, cx);
    send(
        port,
        SearchMessage::Results {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(vec![note(0, "alpha"), note(1, "beta")]),
        },
        cx,
    );
    cx.executor().advance_clock(CHANGE_DELAY);
    cx.run_until_parked();
    (launcher, cx)
}

#[gpui::test]
fn a_refresh_that_changes_the_rows_actions_ends_its_question(cx: &mut TestAppContext) {
    let port = held_searches();
    let (launcher, cx) = held_notes(&port, cx);
    press(cx, "cmd-backspace");
    assert!(waiting(&launcher, cx));

    let mut kept = note(0, "alpha");
    kept.actions.retain(|action| action.slot != Slot::Delete);
    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(vec![kept, note(1, "beta")]),
        },
        cx,
    );

    assert!(!waiting(&launcher, cx), "the row reads otherwise");
    assert_eq!(port.executed().len(), 0);
}

#[gpui::test]
fn a_refresh_that_leaves_the_row_as_it_was_keeps_its_question(cx: &mut TestAppContext) {
    let port = held_searches();
    let (launcher, cx) = held_notes(&port, cx);
    press(cx, "cmd-backspace");

    send(
        &port,
        SearchMessage::Refreshed {
            source: ResultSource::Gadget { id: gid("test") },
            entries: hits::answered(vec![note(0, "alpha"), note(1, "beta"), note(2, "gamma")]),
        },
        cx,
    );

    assert!(waiting(&launcher, cx));
    press_and_release(cx, "enter");
    assert_eq!(port.executed().len(), 1);
}
