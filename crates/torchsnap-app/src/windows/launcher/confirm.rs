// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation of a view's destructive action: `<slot label>: <stop
//! title>?` in a modal dialog over the launcher's card, with Cancel and
//! the action.
//!
//! The launcher draws it from host strings, so a gadget never sees or
//! shapes it. Focus opens on the action's button: Return or Space presses
//! the focused button, Tab and the arrows move between the two, and
//! Escape cancels. A held key that
//! repeats onto the button presses nothing, so the Return that asked does
//! not also answer.

use std::rc::Rc;

use gpui::{
    AnyElement, App, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Styled, Window, div, px,
};
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::layout::Card;
use torchsnap_ui::overlay::modal::Modal;

use super::actions::{CONFIRM_CONTEXT, CONTENT_FOCUS};
use super::view_stops::StopKey;
use crate::ports::launcher::ActionSlot;

/// A destructive action waiting for the user's word, with what it ran on
/// when the overlay opened. A newer tree that changes the stop closes the
/// overlay, so confirming runs the same action, found again in the tree
/// painted by then.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Confirmation {
    pub(super) version: u64,
    pub(super) path: String,
    pub(super) slot: ActionSlot,
    pub(super) stop: StopKey,
    /// What the stop read and ran when the overlay opened; a tree that
    /// changes it closes the overlay.
    pub(super) fingerprint: Option<u64>,
    /// The action's label, as the footer names it.
    pub(super) label: String,
    pub(super) title: String,
}

impl Confirmation {
    /// `<slot label>: <stop title>?`
    pub(super) fn question(&self) -> String {
        format!("{}: {}?", self.label, self.title)
    }
}

/// The dialog over the card, to be drawn as the last child of the
/// element that holds the card and has its size. `on_confirm` runs on the
/// action's button, `on_cancel` on Cancel and on Escape.
pub(super) fn modal(
    confirmation: &Confirmation,
    (cancel_focus, confirm_focus): (&FocusHandle, &FocusHandle),
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_cancel = Rc::new(on_cancel);
    let on_escape = on_cancel.clone();
    let dialog = Modal::new("view-confirmation", confirmation.question())
        .scrim_radius(px(Card::CORNER_RADIUS))
        .secondary(
            Button::new("view-confirm-cancel", "Cancel")
                .track_focus(cancel_focus)
                .on_click(move |window, cx| on_cancel(window, cx)),
        )
        .primary(
            Button::new("view-confirm", confirmation.label.clone())
                .variant(ButtonVariant::Destructive)
                .on_click(on_confirm),
        )
        .primary_focus(confirm_focus.clone())
        .on_cancel(move |window, cx| on_escape(window, cx));
    // The content-focus context turns off the launcher's Return, arrows
    // and slot keys while a button has focus; the confirmation's own
    // context gives the arrows to the buttons.
    div()
        .absolute()
        .inset_0()
        .key_context(CONTENT_FOCUS)
        .child(
            div()
                .absolute()
                .inset_0()
                .key_context(CONFIRM_CONTEXT)
                .capture_key_down(|event: &KeyDownEvent, _, cx| {
                    if is_held_press(event) {
                        cx.stop_propagation();
                    }
                })
                .child(dialog),
        )
        .into_any_element()
}

/// A Return or Space the platform repeats while the key stays down. GPUI
/// turns a press of either into a click of the focused button when the key
/// comes up, so a repeat that reached the button would answer for the user.
fn is_held_press(event: &KeyDownEvent) -> bool {
    let key = event.keystroke.key.as_str();
    event.is_held && matches!(key, "enter" | "space")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delete_of(title: &str) -> Confirmation {
        Confirmation {
            version: 3,
            path: "/c/i0".into(),
            slot: ActionSlot::Delete,
            stop: StopKey::Item("k".into()),
            fingerprint: Some(7),
            label: "Delete".into(),
            title: title.into(),
        }
    }

    #[test]
    fn the_question_names_the_action_and_the_stop() {
        assert_eq!(delete_of("Trip ideas").question(), "Delete: Trip ideas?");
    }
}
