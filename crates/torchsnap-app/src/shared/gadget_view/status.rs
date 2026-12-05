// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's status line: one muted line below the list that says what
//! the gadget is doing, such as "Syncing".

use gpui::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px};
use torchsnap_gadget_ui::ui::TextStyle;
use torchsnap_ui::a11y::{Accessible, Role};
use torchsnap_ui::theme::Theme;

use super::content::text_size;

/// The id of the line, and the selector tests find it by.
pub(super) const STATUS_ID: &str = "view-status";

/// Room left and right of the line, as a row's text has.
const PADDING_X: f32 = 16.0;

#[derive(gpui::IntoElement)]
struct StatusLine {
    text: SharedString,
}

impl gpui::RenderOnce for StatusLine {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::of(cx);
        let caption = text_size(TextStyle::Caption, &theme.metrics);
        Accessible::labelled(Role::Label, self.text.clone())
            .apply(gpui::InteractiveElement::id(div(), STATUS_ID))
            .px(px(PADDING_X))
            .text_size(caption.size)
            .line_height(caption.line_height)
            .text_color(theme.colors.text_secondary)
            .truncate()
            .child(self.text)
    }
}

/// The status line for `text`.
pub(super) fn line(text: &str) -> AnyElement {
    StatusLine {
        text: SharedString::from(text.to_owned()),
    }
    .into_any_element()
}
