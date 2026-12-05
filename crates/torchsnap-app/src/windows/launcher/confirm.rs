// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation of a view's destructive action: `<slot label>: <stop
//! title>?` over the view, with Confirm and Cancel.
//!
//! The launcher draws it from host strings, so a gadget never sees or
//! shapes it. Focus stays in the query field: Return confirms through the
//! launcher's Enter, Escape cancels through its one Escape, and the
//! sentence reaches assistive technology through the launcher's
//! announcement, with the two buttons in the accessibility tree for the
//! pointer and for a reader that walks the window.

use gpui::{
    AnyElement, App, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Styled, Window, div,
};
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::theme::{Metrics, Palette};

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

    /// What assistive technology hears when the overlay opens: the
    /// question and the keys that answer it, as focus stays in the field.
    pub(super) fn announcement(&self) -> String {
        format!(
            "{} Confirm with Return, cancel with Escape",
            self.question()
        )
    }
}

/// The overlay over the view's room, with `on_confirm` and `on_cancel`
/// for the buttons.
pub(super) fn overlay(
    confirmation: &Confirmation,
    (palette, metrics): (&Palette, &Metrics),
    (cancel_focus, confirm_focus): (&FocusHandle, &FocusHandle),
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
    on_cancel: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let question = confirmation.question();
    let card = div()
        .flex()
        .flex_col()
        .gap(Metrics::space(3.))
        .p(Metrics::space(4.))
        .rounded(metrics.radius_lg)
        .border_1()
        .border_color(palette.border)
        .bg(palette.surface)
        .child(
            div()
                .text_size(metrics.text_sm.size)
                .line_height(metrics.text_sm.line_height)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text_primary)
                .child(question.clone()),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap(Metrics::space(2.))
                .child(
                    Button::new("view-confirm-cancel", "Cancel")
                        .track_focus(cancel_focus)
                        .on_click(on_cancel),
                )
                .child(
                    Button::new("view-confirm", confirmation.label.clone())
                        .variant(ButtonVariant::Destructive)
                        .track_focus(confirm_focus)
                        .on_click(on_confirm),
                ),
        );
    Accessible::labelled(Role::Dialog, question)
        .apply(
            div()
                .id("view-confirmation")
                .debug_selector(|| "view-confirmation".into())
                // The rows beneath take no pointer while it shows.
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(palette.surface.opacity(0.85))
                // The view below takes no click while the question waits.
                .occlude()
                .child(card),
        )
        .into_any_element()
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

    #[test]
    fn the_announcement_says_which_keys_answer() {
        assert_eq!(
            delete_of("Trip ideas").announcement(),
            "Delete: Trip ideas? Confirm with Return, cancel with Escape"
        );
    }
}
