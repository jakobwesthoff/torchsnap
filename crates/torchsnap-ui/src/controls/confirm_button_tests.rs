// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::controls::testing::{Count, click_selector, focus_first_tab_stop, press, target};
use crate::test_support::{laid_out_height, probe};

fn button(id: &'static str, confirmed: &Count) -> ConfirmButton {
    let confirmed = confirmed.clone();
    ConfirmButton::new(id, "Clear", "Confirm", "Cancel").on_confirm(move |_, _| confirmed.bump())
}

fn is_armed(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("confirm-yes").is_some()
}

/// Draws a frame without any input, as a re-render by the owner does.
fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn both_steps_take_the_height_of_their_buttons(cx: &mut TestAppContext) {
    for size in [ButtonSize::Regular, ButtonSize::Small] {
        let (_, cx) = probe(cx, move || {
            target(ConfirmButton::new("c", "Clear", "Confirm", "Cancel").with_size(size))
        });
        let rest = cx.debug_bounds("target").expect("laid out").size.height;
        assert_eq!(
            f32::from(rest),
            f32::from(Button::height(size, &crate::theme::Metrics::standard()))
        );
        click_selector(cx, "confirm-arm");
        let armed = cx.debug_bounds("target").expect("laid out").size.height;
        assert_eq!(
            f32::from(armed),
            f32::from(Button::height(size, &crate::theme::Metrics::standard()))
        );
    }
    let height = laid_out_height(cx, || {
        ConfirmButton::new("c", "Clear", "Confirm", "Cancel").into_any_element()
    });
    assert_eq!(
        height,
        f32::from(crate::theme::Metrics::standard().control_lg)
    );
}

#[gpui::test]
fn the_first_press_arms_and_only_confirm_runs_the_action(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed))
    });
    assert!(!is_armed(cx));
    click_selector(cx, "confirm-arm");
    assert!(is_armed(cx));
    assert_eq!(confirmed.get(), 0);
    click_selector(cx, "confirm-yes");
    assert_eq!(confirmed.get(), 1);
    assert!(!is_armed(cx), "the button is back at the first step");
}

#[gpui::test]
fn cancel_returns_to_the_first_step_without_running_the_action(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed))
    });
    click_selector(cx, "confirm-arm");
    click_selector(cx, "confirm-no");
    assert!(!is_armed(cx));
    assert_eq!(confirmed.get(), 0);
}

#[gpui::test]
fn the_keyboard_arms_and_confirms_with_enter_and_space(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert!(is_armed(cx));
    // Focus moves to the confirm button as it appears, so the next
    // key press answers the question without another Tab.
    redraw(cx);
    press(cx, "space");
    assert_eq!(confirmed.get(), 1);
}

#[gpui::test]
fn escape_cancels_the_question_and_focus_returns_to_the_arming_button(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    redraw(cx);
    press(cx, "escape");
    redraw(cx);
    assert!(!is_armed(cx));
    press(cx, "enter");
    assert!(is_armed(cx), "the arming button has focus again");
    assert_eq!(confirmed.get(), 0);
}

#[gpui::test]
fn cancel_and_confirm_by_keyboard_give_focus_back_to_the_arming_button(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    redraw(cx);
    cx.update(|window, cx| window.focus_next(cx));
    press(cx, "enter");
    redraw(cx);
    assert!(!is_armed(cx), "Cancel is the next stop after Confirm");
    press(cx, "enter");
    redraw(cx);
    press(cx, "space");
    redraw(cx);
    assert_eq!(confirmed.get(), 1);
    press(cx, "enter");
    assert!(is_armed(cx), "confirming also returns focus");
}

#[gpui::test]
fn the_first_button_takes_the_given_kind_and_is_outline_without_one(cx: &mut TestAppContext) {
    use crate::test_support::ring::fill_colour;

    let kind = Rc::new(Cell::new(None));
    let (_, cx) = probe(cx, {
        let kind = kind.clone();
        move || {
            let button = button("clear", &Count::default());
            let button = match kind.get() {
                Some(kind) => button.kind(kind),
                None => button,
            };
            // Away from the test window's pointer, which starts at the
            // top left and would darken the fill.
            target(gpui::div().pt(gpui::px(40.)).child(button))
        }
    });
    assert_eq!(
        fill_colour(cx, "confirm-arm"),
        None,
        "an outline has no fill"
    );

    kind.set(Some(ButtonKind::Filled(Scale::Danger)));
    redraw(cx);
    let accent = cx.update(|_, cx| {
        crate::primitive::style::colour(
            torchsnap_ui_kit::tokens::Color::Accent(torchsnap_ui_kit::tokens::Step::of(9)),
            &crate::theme::Theme::of(cx),
        )
    });
    let fill = fill_colour(cx, "confirm-arm").expect("a filled kind has a fill");
    assert_ne!(
        fill, accent,
        "the fill is the danger scale's, not the accent's"
    );

    // The button that confirms is the danger one whatever the first was.
    kind.set(None);
    redraw(cx);
    click_selector(cx, "confirm-arm");
    let on_the_button = cx.debug_bounds("confirm-yes").expect("laid out").center();
    // The pointer moves on the button before it leaves, as a hand moves it.
    // GPUI learns of the hover from a move, and without one it would not
    // repaint the button when the pointer leaves.
    for position in [on_the_button, gpui::point(gpui::px(300.), gpui::px(300.))] {
        cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
    }
    assert_eq!(fill_colour(cx, "confirm-yes"), Some(fill));
}

/// A window root that keeps focus, as the app's windows do.
struct Kept {
    root: FocusHandle,
    _keep: gpui::Subscription,
}

impl gpui::Render for Kept {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .track_focus(&self.root)
            .child(ConfirmButton::new("clear", "Clear", "Confirm", "Cancel"))
    }
}

#[gpui::test]
fn the_hand_over_wins_over_keep_focus_in_both_directions(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let root = cx.focus_handle();
        let keep = crate::actions::keep_focus(&root, window, cx);
        Kept { root, _keep: keep }
    });
    // GPUI reports focus changes only for the active window.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let root = view.read_with(cx, |kept, _| kept.root.clone());
    focus_first_tab_stop(cx);
    let arm = cx
        .update(|window, cx| window.focused(cx))
        .expect("arm has focus");

    press(cx, "enter");
    redraw(cx);
    let confirm = cx
        .update(|window, cx| window.focused(cx))
        .expect("the question has focus");
    assert!(is_armed(cx));
    assert!(confirm != root && confirm != arm, "focus is on Confirm");

    press(cx, "escape");
    redraw(cx);
    assert!(!is_armed(cx));
    let back = cx.update(|window, cx| window.focused(cx));
    assert_eq!(
        back,
        Some(arm),
        "focus is on the arming button, not the window"
    );
}

#[gpui::test]
fn escape_is_left_to_the_window_unless_a_question_is_open(cx: &mut TestAppContext) {
    use gpui::{InteractiveElement, KeyDownEvent};
    let escapes = Count::default();
    let (_, cx) = probe(cx, {
        let escapes = escapes.clone();
        move || {
            let escapes = escapes.clone();
            gpui::div()
                .on_key_down(move |event: &KeyDownEvent, _, _| {
                    if event.keystroke.key == "escape" {
                        escapes.bump();
                    }
                })
                .child(button("clear", &Count::default()))
                .into_any_element()
        }
    });
    focus_first_tab_stop(cx);
    press(cx, "escape");
    assert_eq!(escapes.get(), 1, "nothing to cancel, so the window gets it");
    press(cx, "enter");
    redraw(cx);
    press(cx, "escape");
    assert_eq!(escapes.get(), 1, "the question took the key");
}

#[test]
fn the_open_question_is_a_group_named_by_the_question() {
    assert_eq!(
        question_accessible(&"Really delete?".into()),
        Accessible::labelled(Role::Group, "Really delete?")
    );
}

#[gpui::test]
fn a_disabled_button_cannot_be_armed(cx: &mut TestAppContext) {
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let confirmed = confirmed.clone();
        move || target(button("clear", &confirmed).disabled(true))
    });
    click_selector(cx, "confirm-arm");
    focus_first_tab_stop(cx);
    press(cx, "enter");
    assert!(!is_armed(cx));
    assert_eq!(confirmed.get(), 0);
}

#[gpui::test]
fn the_armed_step_survives_a_redraw_and_ends_with_a_changed_id(cx: &mut TestAppContext) {
    let id = Rc::new(Cell::new("first"));
    let confirmed = Count::default();
    let (_, cx) = probe(cx, {
        let id = id.clone();
        let confirmed = confirmed.clone();
        move || target(button(id.get(), &confirmed))
    });
    click_selector(cx, "confirm-arm");
    redraw(cx);
    redraw(cx);
    assert!(is_armed(cx), "the state outlives frames");
    id.set("second");
    redraw(cx);
    assert!(!is_armed(cx), "a new id starts at the first step");
}
