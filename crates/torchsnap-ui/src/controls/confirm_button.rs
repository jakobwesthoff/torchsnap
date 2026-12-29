// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ConfirmButton`: a button for an action that cannot be undone. The
//! first press asks, a second press on "confirm" runs the action.

use crate::flex::h_flex;
use std::rc::Rc;
use torchsnap_ui_kit::components::ButtonKind;
use torchsnap_ui_kit::tokens::Scale;

use gpui::{
    App, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, px,
};

use super::button::Button;
use super::interaction::Handler;
use crate::a11y::{Accessible, Role};
use crate::traits::{Disableable, Sizable};
use torchsnap_ui_kit::components::ButtonSize;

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
    kind: ButtonKind,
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
            kind: ButtonKind::Outline,
            size: ButtonSize::default(),
            disabled: false,
            on_confirm: None,
        }
    }

    /// The kind of the first button, `Outline` unless set. The button that
    /// confirms is always the danger one.
    #[must_use]
    pub fn kind(mut self, kind: ButtonKind) -> Self {
        self.kind = kind;
        self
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

        let row = h_flex().items_center().gap(px(4.));
        if !armed {
            let arm = Button::new((self.id.clone(), "arm"), self.label)
                .kind(self.kind)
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
            .kind(ButtonKind::Filled(Scale::Danger))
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
            .kind(ButtonKind::Outline)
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
    fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

#[cfg(test)]
#[path = "confirm_button_tests.rs"]
mod tests;
