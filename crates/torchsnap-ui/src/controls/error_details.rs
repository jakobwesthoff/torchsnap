// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ErrorDetails`: the reason of a failure in a box and a button that
//! copies the full detail, so a person can send it along.

use gpui::{
    App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString,
    Styled, Window, div, px,
};

use super::CopyButton;
use crate::a11y::{Accessible, Role};
use crate::theme;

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

    /// The failure interrupts a screen reader and carries the reason as
    /// its name, since the message is a string child it cannot see.
    fn accessible(&self) -> Accessible {
        Accessible::labelled(Role::Alert, self.message.clone())
    }
}

impl RenderOnce for ErrorDetails {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let selector = self.id.to_string();
        let message_box = self
            .accessible()
            .apply(div().id(ElementId::from(self.id.clone())))
            .debug_selector(move || selector)
            .p(px(12.))
            .rounded(px(6.))
            .bg(palette.surface_inset)
            .text_size(px(13.))
            .text_color(palette.text_secondary)
            .child(self.message);
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(message_box)
            .child(div().flex().child(CopyButton::new(
                SharedString::from(format!("{}-copy", self.id)),
                self.details,
                self.copy_label,
                self.copied_label,
            )))
    }
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::test_support::{laid_out_height, probe};

    fn details() -> ErrorDetails {
        ErrorDetails::new(
            "failure",
            "No network",
            "error: dns",
            "Copy details",
            "Copied",
        )
    }

    #[test]
    fn the_message_is_an_alert_named_by_its_text() {
        assert_eq!(
            details().accessible(),
            Accessible::labelled(Role::Alert, "No network")
        );
    }

    #[gpui::test]
    fn the_message_box_is_found_by_the_id_and_the_button_sits_below_it(cx: &mut TestAppContext) {
        let whole = laid_out_height(cx, || details().into_any_element());
        let (_, cx) = probe(cx, || details().into_any_element());
        let message = cx.debug_bounds("failure").expect("the message box");
        assert!(whole > f32::from(message.size.height));
    }
}
