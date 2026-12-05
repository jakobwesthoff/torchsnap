// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A view's status line: one muted line below the list that says what
//! the gadget is doing, such as "Syncing".

use gpui::{AnyElement, App, IntoElement, ParentElement, SharedString, Styled, Window, div, px};
use torchsnap_gadget_ui::ui::TextStyle;
use torchsnap_gadget_ui_host::model::{ValidKind, ValidNode, ValidView};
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

/// What a view says by itself to assistive technology, which the
/// launcher's announcer speaks when it changes: the static text above its
/// collection, then its status line. Times and progress change on their
/// own and are left out, so a clock does not keep the reader talking.
/// `None` for a view that says nothing.
pub fn announced_text<I>(view: &ValidView<I>) -> Option<String> {
    fn texts<'a, I>(node: &'a ValidNode<I>, out: &mut Vec<&'a str>) {
        match node.kind() {
            ValidKind::Stack { children, .. } => {
                for child in children {
                    texts(child, out);
                }
            }
            ValidKind::Text { content, .. } => out.push(content),
            ValidKind::Badge { label, .. } => out.push(label),
            _ => {}
        }
    }
    let mut parts = Vec::new();
    for node in view.header() {
        texts(node, &mut parts);
    }
    parts.extend(view.status());
    let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join(". "))
}
