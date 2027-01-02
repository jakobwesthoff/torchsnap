// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's overlay, and the gadget's kit dialog in it.

use super::super::*;
use super::support::*;
use crate::test_support::launcher::FakeLauncher;
use crate::test_support::views::ViewCall;
use crate::windows::launcher::Launcher;
use crate::windows::launcher::gadget_view::stack::{OpenOrigin, StackLevel};
use crate::windows::launcher::keys::DETAIL_OVERFLOW;
use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};
use std::sync::Arc;
use torchsnap_ui::overlay::modal::BEHIND_MODAL_HIDDEN_SELECTOR;
use torchsnap_ui_kit::Slot;
use torchsnap_ui_kit::components::scroll_area;
use torchsnap_ui_kit::primitives::{DivProps, OverlayProps};
use torchsnap_ui_kit::text::Line;

// =========================================================
// A view's overlay
// =========================================================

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
// Held keys
// =========================================================

/// A launcher on `=` showing the gadget's kit dialog that asks before a
/// note is deleted, its confirm button selected.
fn on_kit_dialog<'a>(
    port: &Arc<FakeLauncher>,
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
