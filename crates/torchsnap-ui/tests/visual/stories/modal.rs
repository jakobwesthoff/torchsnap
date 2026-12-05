// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stories of the modal. The sample texts are demo content, not strings
//! of the product.

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, Window, div, px};

use super::Story;
use torchsnap_ui::controls::button::{Button, ButtonVariant};
use torchsnap_ui::overlay::modal::Modal;
use torchsnap_ui::prelude::*;
use torchsnap_ui::theme;

/// A stand-in for the window a modal covers: the modal fills its
/// nearest parent, so the story gives it a box of its own with some
/// content behind the scrim.
fn window_behind(modal: Modal, cx: &App) -> AnyElement {
    let palette = theme::palette(cx);
    div()
        .relative()
        .w_full()
        .h(px(300.))
        .overflow_hidden()
        .rounded(px(8.))
        .bg(palette.surface)
        .p(px(16.))
        .text_color(palette.text_primary)
        .child("Content of the window behind the modal")
        .child(modal)
        .into_any_element()
}

fn confirm(_: &mut Window, cx: &mut App) -> AnyElement {
    let modal = Modal::new("story-modal-confirm", "Install gadget")
        .child(div().text_sm().child("The gadget asks for no permissions."))
        .secondary(Button::new("story-modal-confirm-cancel", "Cancel"))
        .primary(
            Button::new("story-modal-confirm-install", "Install").variant(ButtonVariant::Primary),
        );
    window_behind(modal, cx)
}

fn destructive(_: &mut Window, cx: &mut App) -> AnyElement {
    let modal = Modal::new("story-modal-destructive", "Delete the gadget data")
        .child(
            div()
                .text_sm()
                .child("This removes its settings and files."),
        )
        .secondary(Button::new("story-modal-destructive-cancel", "Keep"))
        .primary(
            Button::new("story-modal-destructive-delete", "Delete")
                .variant(ButtonVariant::Destructive),
        );
    window_behind(modal, cx)
}

fn primary_disabled(_: &mut Window, cx: &mut App) -> AnyElement {
    let modal = Modal::new("story-modal-disabled", "Reading the gadget")
        .child(div().text_sm().child("The file is still being read."))
        .secondary(Button::new("story-modal-disabled-cancel", "Cancel"))
        .primary(
            Button::new("story-modal-disabled-install", "Install")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        );
    window_behind(modal, cx)
}

pub const STORIES: &[Story] = &[
    Story::new("Modal", "confirm", confirm).sized(480.0, 300.0),
    Story::new("Modal", "destructive", destructive).sized(480.0, 300.0),
    Story::new("Modal", "primary disabled", primary_disabled).sized(480.0, 300.0),
];

#[path = "modal_tests.rs"]
mod tests;
