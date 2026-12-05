// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A badge: a short label on a faint fill of its scale.

use super::{fixed, flex, line_text, padding};
use crate::text::Line;
use crate::tokens::{Axis, Color, Look, Radius, Scale, Step, Style, TextSize, Weight};
use crate::{Primitive, Size};

/// How tall a badge is.
pub const BADGE_HEIGHT: f32 = 20.0;

/// A badge reading `label` on step 3 of `scale`, the fill of an element at
/// rest, and on step 4 in a selected row, where the light selection fill is
/// step 3 of the accent and would swallow the badge. The label takes the colour text and icons of that scale take
/// elsewhere: the secondary text on a neutral badge, the plain text on a
/// warning one, as the amber is too light to read on its own fill, and the
/// text step 11 of the scale on an accent, danger, success or info one, as
/// the host's accent and error text.
pub fn badge<A>(label: impl Into<Line>, scale: Scale) -> Primitive<A> {
    let text_color = match scale {
        Scale::Neutral => Color::TextSecondary,
        Scale::Warning => Color::Text,
        Scale::Accent | Scale::Danger | Scale::Success | Scale::Info => scale.step(Step::of(11)),
    };
    let text = line_text(&label.into(), TextSize::Xs, Weight::Medium, text_color);
    let mut props = flex(Axis::Horizontal, 0.0, vec![text]);
    props.layout.padding = padding(6.0, 6.0, 0.0, 0.0);
    props.sizing = fixed(Size::Auto, Size::Points(BADGE_HEIGHT));
    props.look = Look {
        base: Style {
            fill: Some(scale.step(Step::of(3))),
            radius: Some(Radius::Sm),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(scale.step(Step::of(4))),
            ..Style::default()
        }),
        ..Look::default()
    };
    Primitive::from(props)
}
