// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A badge: a short label on a faint fill of its tone.

use super::{fixed, flex, line_text, padding};
use crate::text::Line;
use crate::tokens::{Axis, Fill, Look, Radius, Style, TextSize, Tone, Weight};
use crate::{Primitive, Size};

/// How tall a badge is.
pub const BADGE_HEIGHT: f32 = 20.0;

/// A badge reading `label` in `tone`. A normal or muted badge is neutral:
/// its text takes the muted tone, as on the faint grey fill.
pub fn badge<A>(label: &Line, tone: Tone) -> Primitive<A> {
    let text_tone = match tone {
        Tone::Normal | Tone::Muted => Tone::Muted,
        other => other,
    };
    let text = line_text(label, TextSize::Xs, Weight::Medium, text_tone);
    let mut props = flex(Axis::Horizontal, 0.0, vec![text]);
    props.layout.padding = padding(6.0, 6.0, 0.0, 0.0);
    props.sizing = fixed(Size::Auto, Size::Points(BADGE_HEIGHT));
    props.look = Look {
        base: Style {
            fill: Some(Fill::Tint(tone)),
            radius: Some(Radius::Small),
            ..Style::default()
        },
        ..Look::default()
    };
    Primitive::from(props)
}
