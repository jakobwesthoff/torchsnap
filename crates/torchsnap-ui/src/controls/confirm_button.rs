// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ConfirmButton`: a button for an action that cannot be undone. The
//! first press asks, a second press on "confirm" runs the action.

use std::rc::Rc;

use gpui::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, px,
};

use super::button::{Button, ButtonVariant};
use super::interaction::Handler;
use crate::a11y::{Accessible, Role};
use crate::traits::{ControlSize, Disableable, Sizable};

/// Which button of the other step takes focus when it appears.
#[derive(Clone, Copy)]
enum Handover {
    /// The question was asked: focus the confirm button.
    ToConfirm,
    /// The question ended: focus the arming button again.
    ToArm,
}

/// What the button keeps between frames.
struct ConfirmState {
    /// Whether the button waits for its confirmation.
    armed: bool,
    /// A step changed and its first button has not taken focus yet.
    handover: Option<Handover>,
    arm: FocusHandle,
    confirm: FocusHandle,
}

#[derive(IntoElement)]
pub struct ConfirmButton {
    id: ElementId,
    label: SharedString,
    confirm_label: SharedString,
    cancel_label: SharedString,
    size: ControlSize,
    disabled: bool,
    on_confirm: Option<Handler>,
}

impl ConfirmButton {
    /// A button showing `label`. After a press it shows `confirm_label`
    /// and `cancel_label` in its place. The state of the two steps is
    /// kept under `id`, so a changed id starts at the first step.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        confirm_label: impl Into<SharedString>,
        cancel_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            confirm_label: confirm_label.into(),
            cancel_label: cancel_label.into(),
            size: ControlSize::default(),
            disabled: false,
            on_confirm: None,
        }
    }

    /// Runs when the person confirms, never on the first press.
    #[must_use]
    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(handler));
        self
    }
}

/// The open question: the buttons answering it form a group named by it.
fn question_accessible(question: &SharedString) -> Accessible {
    Accessible::labelled(Role::Group, question.clone())
}

impl RenderOnce for ConfirmButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, cx| ConfirmState {
            armed: false,
            handover: None,
            arm: cx.focus_handle(),
            confirm: cx.focus_handle(),
        });
        let (armed, arm_handle, confirm_handle) = {
            let state = state.read(cx);
            (state.armed, state.arm.clone(), state.confirm.clone())
        };
        let set_armed = {
            let state = state.clone();
            move |armed: bool, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.armed = armed;
                    state.handover = Some(if armed {
                        Handover::ToConfirm
                    } else {
                        Handover::ToArm
                    });
                    cx.notify();
                });
            }
        };

        // The button that was pressed is gone after a step change, and
        // with it the focus, which would otherwise fall to the window. The
        // deferred call runs once this frame is drawn, so the handle is
        // attached to its button by then.
        if let Some(handover) = state.update(cx, |state, _| state.handover.take()) {
            let target = match handover {
                Handover::ToConfirm => confirm_handle.clone(),
                Handover::ToArm => arm_handle.clone(),
            };
            window.defer(cx, move |window, cx| target.focus(window, cx));
        }

        let row = div().flex().items_center().gap(px(4.));
        if !armed {
            let arm = Button::new((self.id.clone(), "arm"), self.label)
                .variant(ButtonVariant::Outline)
                .with_size(self.size)
                .disabled(self.disabled)
                .track_focus(&arm_handle)
                .on_click(move |_, cx| set_armed(true, cx));
            return row
                .child(div().debug_selector(|| "confirm-arm".into()).child(arm))
                .into_any_element();
        }

        let on_confirm = self.on_confirm;
        let question = self.confirm_label.clone();
        let confirm = Button::new((self.id.clone(), "confirm"), self.confirm_label)
            .variant(ButtonVariant::Destructive)
            .with_size(self.size)
            .disabled(self.disabled)
            .track_focus(&confirm_handle)
            .on_click({
                let set_armed = set_armed.clone();
                move |window, cx| {
                    set_armed(false, cx);
                    if let Some(on_confirm) = &on_confirm {
                        on_confirm(window, cx);
                    }
                }
            });
        let cancel = Button::new((self.id.clone(), "cancel"), self.cancel_label)
            .variant(ButtonVariant::Quiet)
            .with_size(self.size)
            .on_click({
                let set_armed = set_armed.clone();
                move |_, cx| set_armed(false, cx)
            });
        // Escape takes back the question. With no question open it is not
        // handled here, so it still reaches the window.
        let escape = {
            let set_armed = set_armed.clone();
            move |event: &KeyDownEvent, _: &mut Window, cx: &mut App| {
                let keystroke = &event.keystroke;
                if keystroke.key == "escape" && !keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    set_armed(false, cx);
                }
            }
        };
        question_accessible(&question)
            .apply(
                row.id((self.id.clone(), "question"))
                    .on_key_down(escape)
                    .child(div().debug_selector(|| "confirm-yes".into()).child(confirm))
                    .child(div().debug_selector(|| "confirm-no".into()).child(cancel)),
            )
            .into_any_element()
    }
}

/// A disabled button cannot be armed and cannot confirm.
impl Disableable for ConfirmButton {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Sizable for ConfirmButton {
    fn with_size(mut self, size: ControlSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::controls::testing::{Count, click_selector, focus_first_tab_stop, press, target};
    use crate::test_support::{laid_out_height, probe};

    fn button(id: &'static str, confirmed: &Count) -> ConfirmButton {
        let confirmed = confirmed.clone();
        ConfirmButton::new(id, "Clear", "Confirm", "Cancel")
            .on_confirm(move |_, _| confirmed.bump())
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
        for size in [ControlSize::Regular, ControlSize::Small] {
            let (_, cx) = probe(cx, move || {
                target(ConfirmButton::new("c", "Clear", "Confirm", "Cancel").with_size(size))
            });
            let rest = cx.debug_bounds("target").expect("laid out").size.height;
            assert_eq!(f32::from(rest), Button::height(size));
            click_selector(cx, "confirm-arm");
            let armed = cx.debug_bounds("target").expect("laid out").size.height;
            assert_eq!(f32::from(armed), Button::height(size));
        }
        let height = laid_out_height(cx, || {
            ConfirmButton::new("c", "Clear", "Confirm", "Cancel").into_any_element()
        });
        assert_eq!(height, Button::HEIGHT);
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
    fn cancel_and_confirm_by_keyboard_give_focus_back_to_the_arming_button(
        cx: &mut TestAppContext,
    ) {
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
}
