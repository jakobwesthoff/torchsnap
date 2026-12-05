// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ConfirmButton`: a button for an action that cannot be undone. The
//! first press asks, a second press on "confirm" runs the action.

use std::rc::Rc;

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, px,
};

use super::button::{Button, ButtonSize, ButtonVariant};
use super::interaction::Handler;

/// Whether the button waits for its confirmation.
#[derive(Default)]
struct ConfirmState {
    armed: bool,
}

#[derive(IntoElement)]
pub struct ConfirmButton {
    id: ElementId,
    label: SharedString,
    confirm_label: SharedString,
    cancel_label: SharedString,
    size: ButtonSize,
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
            size: ButtonSize::default(),
            disabled: false,
            on_confirm: None,
        }
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// A disabled button cannot be armed and cannot confirm.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs when the person confirms, never on the first press.
    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ConfirmButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ConfirmState::default());
        let armed = state.read(cx).armed;
        let set_armed = {
            let state = state.clone();
            move |armed: bool, cx: &mut App| {
                state.update(cx, |state, cx| {
                    state.armed = armed;
                    cx.notify();
                });
            }
        };

        let row = div().flex().items_center().gap(px(4.));
        if !armed {
            let arm = Button::new((self.id.clone(), "arm"), self.label)
                .variant(ButtonVariant::Outline)
                .size(self.size)
                .disabled(self.disabled)
                .on_click(move |_, cx| set_armed(true, cx));
            return row.child(div().debug_selector(|| "confirm-arm".into()).child(arm));
        }

        let on_confirm = self.on_confirm;
        let confirm = Button::new((self.id.clone(), "confirm"), self.confirm_label)
            .variant(ButtonVariant::Destructive)
            .size(self.size)
            .disabled(self.disabled)
            .on_click({
                let set_armed = set_armed.clone();
                move |window, cx| {
                    set_armed(false, cx);
                    if let Some(on_confirm) = &on_confirm {
                        on_confirm(window, cx);
                    }
                }
            });
        let cancel = Button::new((self.id, "cancel"), self.cancel_label)
            .variant(ButtonVariant::Quiet)
            .size(self.size)
            .on_click(move |_, cx| set_armed(false, cx));
        row.child(div().debug_selector(|| "confirm-yes".into()).child(confirm))
            .child(div().debug_selector(|| "confirm-no".into()).child(cancel))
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
        for size in [ButtonSize::Regular, ButtonSize::Small] {
            let (_, cx) = probe(cx, move || {
                target(ConfirmButton::new("c", "Clear", "Confirm", "Cancel").size(size))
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
        // The arming button is gone with its focus, so Tab starts again at
        // the confirm button, the first tab stop of the second step.
        redraw(cx);
        focus_first_tab_stop(cx);
        press(cx, "space");
        assert_eq!(confirmed.get(), 1);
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
