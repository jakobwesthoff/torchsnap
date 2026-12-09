// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ErrorDetails`: the reason of a failure in an error banner and a
//! button that copies the full detail, so a person can send it along.

use crate::flex::{h_flex, v_flex};
use gpui::{
    App, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window,
    div, px,
};

use super::CopyButton;
use crate::layout::banner::{Banner, BannerKind};

#[derive(IntoElement)]
pub struct ErrorDetails {
    id: SharedString,
    message: SharedString,
    details: SharedString,
    copy_label: SharedString,
    copied_label: SharedString,
}

impl ErrorDetails {
    /// `id` names the message box (tests find it under that selector too)
    /// and prefixes the copy button's id, so it must be unique in the
    /// window. `details` is what the button puts on the clipboard.
    pub fn new(
        id: impl Into<SharedString>,
        message: impl Into<SharedString>,
        details: impl Into<SharedString>,
        copy_label: impl Into<SharedString>,
        copied_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            message: message.into(),
            details: details.into(),
            copy_label: copy_label.into(),
            copied_label: copied_label.into(),
        }
    }
}

impl RenderOnce for ErrorDetails {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        // The error banner gives the reason its colours, its icon and the
        // alert that interrupts a screen reader.
        let selector = self.id.to_string();
        let message_box = div().debug_selector(move || selector).child(Banner::new(
            self.id.clone(),
            BannerKind::Error,
            self.message,
        ));
        v_flex()
            .gap(px(8.))
            .child(message_box)
            .child(h_flex().child(CopyButton::new(
                SharedString::from(format!("{}-copy", self.id)),
                self.details,
                self.copy_label,
                self.copied_label,
            )))
    }
}

#[cfg(test)]
#[path = "error_details_tests.rs"]
mod tests;
