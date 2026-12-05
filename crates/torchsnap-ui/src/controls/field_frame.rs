// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `FieldFrame`: the box a [`TextField`] is drawn in. The field itself
//! has no border, fill or focus ring, as its owner decides what it sits in.
//! The frame gives it the look of a [`Select`] of the same
//! size: the same box, the same ring, the same height.
//!
//! The frame registers no key handler, so a key the field does not use,
//! Escape among them, goes on to the frame's parent. A page that gives a
//! field's stored value back on Escape listens there.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, Entity, Focusable as _, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Styled, Window, div, px,
};
use torchsnap_ui_kit::components::ButtonSize;

use crate::text::text_field::TextField;
use crate::theme;
use crate::traits::Sizable;

use super::field_box::field_box;
use super::select::Select;

/// The box of one [`TextField`].
#[derive(IntoElement)]
pub struct FieldFrame {
    field: Entity<TextField>,
    size: ButtonSize,
    /// `None` fills the room a flex row leaves.
    width: Option<f32>,
    invalid: bool,
}

impl FieldFrame {
    /// A frame of the small size and [`Select::DEFAULT_WIDTH`] round
    /// `field`.
    pub fn new(field: Entity<TextField>) -> Self {
        Self {
            field,
            size: ButtonSize::Small,
            width: Some(Select::DEFAULT_WIDTH),
            invalid: false,
        }
    }

    /// A fixed width in logical pixels.
    #[must_use]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Fills the room the frame's flex row leaves and may shrink below the
    /// width of the text in it. A frame fills by choice: one that did so by
    /// default would grow in height inside a column.
    #[must_use]
    pub fn grow(mut self) -> Self {
        self.width = None;
        self
    }

    /// Draws the border in the danger colour, for a value the owner
    /// refused.
    #[must_use]
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}

/// The frame is as high as a button of the same size.
impl Sizable for FieldFrame {
    fn with_size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for FieldFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let field = self.field;
        // A disabled field keeps the focus it had as it became disabled,
        // but takes no keys, so it shows no ring.
        let focus = field.focus_handle(cx);
        let ring_focus = (!field.read(cx).is_disabled()).then_some(&focus);

        let frame = field_box(self.size, ring_focus, cx)
            .debug_selector(|| "field-frame".into())
            .text_color(palette.text)
            .when(self.invalid, |frame| frame.border_color(palette.danger));
        let frame = match self.width {
            Some(width) => frame.w(px(width)).flex_none(),
            None => frame.flex_1().min_w_0(),
        };
        frame.child(
            div()
                .debug_selector(|| "field-frame-line".into())
                .w_full()
                .child(field),
        )
    }
}

#[cfg(test)]
#[path = "field_frame_tests.rs"]
mod tests;
