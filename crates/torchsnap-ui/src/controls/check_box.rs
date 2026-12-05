// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The box of a checkbox, drawn as the indicator of a row that handles
//! its own clicks, such as the rows of the multi `Select`.

use gpui::{Div, InteractiveElement, ParentElement, Styled, div, px, svg};

use crate::theme::{Colors, Metrics};

/// The Heroicon in the box when it is checked.
const CHECK_ICON_PATH: &str = "heroicons/check.svg";

/// The side of the box.
pub(crate) const BOX: f32 = 16.0;

/// The box, checked or not, without a label or any interaction.
pub(crate) fn check_box(checked: bool, palette: &Colors, metrics: &Metrics) -> Div {
    let check_box = div()
        .debug_selector(|| "checkbox-box".into())
        .size(px(BOX))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(metrics.radius_sm)
        .border_1();
    if checked {
        check_box
            .border_color(palette.accent)
            .bg(palette.accent)
            .child(
                svg()
                    .path(CHECK_ICON_PATH)
                    .size(px(12.))
                    .text_color(palette.on_accent),
            )
    } else {
        check_box.border_color(palette.border).bg(palette.surface)
    }
}

#[cfg(test)]
#[path = "check_box_tests.rs"]
mod tests;
