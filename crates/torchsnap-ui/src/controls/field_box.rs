// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The box of a control that holds a value you pick or type: the trigger of
//! a [`Select`](super::Select) and the frame of a
//! [`FieldFrame`](super::FieldFrame). Both draw it here, so that a select and
//! a field of one size are the same box.

use gpui::{App, Div, FocusHandle, ParentElement, Styled, div};
use torchsnap_ui_kit::components::ButtonSize;
use torchsnap_ui_kit::tokens::TextSize;

use crate::focus_ring::{Placement, focus_ring};
use crate::text::label::ScaleStyled;
use crate::theme::{self, Metrics};

use super::button::Button;

/// The box of a control of `size`: as high as a button of that size, with
/// a 1 px input border, the surface fill and the text of a form field. The
/// caller adds the content and sets the width.
///
/// The focus ring of `focus` stands off the border by the ring's gap. A
/// control that cannot take focus passes `None`.
pub(crate) fn field_box(size: ButtonSize, focus: Option<&FocusHandle>, cx: &App) -> Div {
    let palette = theme::palette(cx);
    let metrics = theme::metrics(cx);
    let radius = metrics.radius_md;
    let boxed = div()
        .flex()
        .items_center()
        .h(Button::height(size, &metrics))
        .px(Metrics::space(2.))
        .rounded(radius)
        .border_1()
        .border_color(palette.border_input)
        .bg(palette.surface)
        .text_scale(TextSize::Md, &metrics);
    match focus {
        Some(handle) => boxed.child(focus_ring(
            handle,
            f32::from(radius),
            Placement::bordered(1.),
            cx,
        )),
        None => boxed,
    }
}
