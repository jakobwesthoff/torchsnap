// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation of a destructive action.

use super::super::*;
use super::support::*;
use crate::ports::launcher::SessionId;
use crate::test_support::ids::gid;
use crate::windows::launcher::escape::EscapeOutcome;
use crate::windows::launcher::{CHANGE_DELAY, Launcher};
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_ui_kit::components::{ListEntry, Subtitle, list_entry};
use torchsnap_ui_kit::text::Line;
use torchsnap_ui_kit::{Actions, Slot};

// =========================================================
// Confirming a destructive action
// =========================================================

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
        .map(|hint| hint.label.as_ref())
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
        launcher.apply_view_message(&gid("calculator"), SessionId(1), changed, window, cx);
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
