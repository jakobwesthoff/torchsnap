// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation of a destructive action of a view's stop or of a result
//! row: `<label>: <title>?` in a modal dialog over the launcher's card,
//! with Cancel and the action.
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
use crate::ports::launcher::{ActionSlot, SourcedEntry};

/// A destructive action waiting for the user's word: its slot on the
/// `target`, and the words the question uses.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Confirmation {
    pub(super) slot: ActionSlot,
    /// The action's label, as the footer names it.
    pub(super) label: String,
    pub(super) title: String,
    pub(super) target: ConfirmTarget,
}

/// What a confirmation runs its slot on.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum ConfirmTarget {
    /// A stop of the shown view, with what it ran on when the question
    /// opened. A newer tree that changes the stop ends the question, so
    /// confirming runs the same action, found again in the tree painted by
    /// then.
    ViewStop {
        version: u64,
        path: String,
        stop: StopKey,
        /// What the stop read and ran when the question opened.
        fingerprint: Option<u64>,
    },
    /// A result row as it read when the question opened. A search message
    /// after which no row reads and runs the same ends the question.
    Row(SourcedEntry),
}

impl Confirmation {
    /// `<label>: <title>?`, or `<title>?` when the title starts with the
    /// label as a whole word, as "Empty Trash" does with "Empty".
    pub(super) fn question(&self) -> String {
        let title = self.title.to_lowercase();
        let label = self.label.to_lowercase();
        let named = title
            .strip_prefix(&label)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '));
        if named {
            format!("{}?", self.title)
        } else {
            format!("{}: {}?", self.label, self.title)
        }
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
            slot: ActionSlot::Delete,
            label: "Delete".into(),
            title: title.into(),
            target: ConfirmTarget::ViewStop {
                version: 3,
                path: "/c/i0".into(),
                stop: StopKey::Item("k".into()),
                fingerprint: Some(7),
            },
        }
    }

    #[test]
    fn the_question_names_the_action_and_the_stop() {
        assert_eq!(delete_of("Trip ideas").question(), "Delete: Trip ideas?");
    }

    /// The system commands' rows: "Empty Trash?", not "Empty: Empty
    /// Trash?".
    #[test]
    fn a_title_that_starts_with_the_label_is_the_question_alone() {
        let ask = |label: &str, title: &str| {
            Confirmation {
                label: label.into(),
                ..delete_of(title)
            }
            .question()
        };
        assert_eq!(ask("Empty", "Empty Trash"), "Empty Trash?");
        assert_eq!(ask("Restart", "Restart"), "Restart?");
        assert_eq!(ask("shut down", "Shut Down"), "Shut Down?");
        // The label is a whole word of the title or no part of it.
        assert_eq!(ask("Delete", "Deleted items"), "Delete: Deleted items?");
        assert_eq!(ask("Log Out", "Log"), "Log Out: Log?");
    }
}
