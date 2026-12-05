// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What holds and separates other content: the card of an inline view, a
//! titled group, a divider and a spacer.

use super::{flex, line_text, padding};
use crate::primitives::{DivProps, Sizing};
use crate::text::Line;
use crate::tokens::{
    Align, Axis, Color, Look, Overflow, OverflowMode, Radius, Step, Style, TextSize, Weight,
};
use crate::{Dimensions, Edges, Primitive, Size};

/// The card's least and greatest height: an inline view above the search
/// results is never shorter or taller.
pub const CARD_MIN_HEIGHT: f32 = 56.0;
pub const CARD_MAX_HEIGHT: f32 = 140.0;

/// The room of a group's title above its body.
pub const GROUP_TITLE_HEIGHT: f32 = 22.0;

/// The card around an inline view: as wide as the list, `CARD_MIN_HEIGHT`
/// to `CARD_MAX_HEIGHT` high, with `child` centred in it. Inside an
/// actionable it marks the selection as a list entry does.
pub fn card<A>(child: Primitive<A>) -> Primitive<A> {
    let mut frame = flex(Axis::Vertical, 0.0, vec![child]);
    frame.layout.align = Align::Stretch;
    frame.layout.justify = crate::tokens::Justify::Center;
    // The 2 px edge is part of the 16 px left inset.
    frame.layout.padding = padding(14.0, 16.0, 12.0, 12.0);
    frame.sizing = Sizing {
        size: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Auto,
        },
        min: Dimensions {
            width: Size::Auto,
            height: Size::Points(CARD_MIN_HEIGHT),
        },
        max: Dimensions {
            width: Size::Auto,
            height: Size::Points(CARD_MAX_HEIGHT),
        },
        ..Sizing::default()
    };
    frame.overflow = Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Hidden,
    };
    frame.look = selection_edge();
    Primitive::from(frame)
}

/// The look of a selectable frame: a clear 2 px left edge that turns into
/// the accent bar, and the selection fill, while the frame is selected.
pub(super) fn selection_edge() -> Look {
    let left = |border| Edges {
        left: Some(border),
        ..Edges::default()
    };
    Look {
        base: Style {
            border: left(Color::Clear),
            border_width: Some(2.0),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(Color::Selection),
            border: left(Color::Accent(Step::of(9))),
            ..Style::default()
        }),
        ..Look::default()
    }
}

/// A group: `children` in a rounded, bordered body with a hairline between
/// each two, under `title` when it has one.
pub fn group<A>(title: Option<&Line>, children: Vec<Primitive<A>>) -> Primitive<A> {
    let mut rows = Vec::with_capacity(children.len() * 2);
    for (index, child) in children.into_iter().enumerate() {
        if index > 0 {
            rows.push(divider(Axis::Vertical));
        }
        rows.push(child);
    }
    let mut body = flex(Axis::Vertical, 0.0, rows);
    body.layout.align = Align::Stretch;
    body.overflow = Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Hidden,
    };
    body.look = Look {
        base: Style {
            fill: Some(Color::Surface),
            border: Edges::all(Some(Color::Border)),
            radius: Some(Radius::Lg),
            ..Style::default()
        },
        ..Look::default()
    };
    let Some(title) = title else {
        return Primitive::from(body);
    };
    let mut heading = flex(
        Axis::Horizontal,
        0.0,
        vec![line_text(
            title,
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )],
    );
    heading.layout.padding = padding(4.0, 4.0, 0.0, 0.0);
    heading.sizing.size.height = Size::Points(GROUP_TITLE_HEIGHT);
    let mut column = flex(
        Axis::Vertical,
        0.0,
        vec![Primitive::from(heading), Primitive::from(body)],
    );
    column.layout.align = Align::Stretch;
    Primitive::from(column)
}

/// A 1 px line between the children of a `div` laid out along `parent`: a
/// horizontal line in a column, a vertical one, as high as a line of body
/// text, in a row.
pub fn divider<A>(parent: Axis) -> Primitive<A> {
    let size = match parent {
        Axis::Vertical => Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Points(1.0),
        },
        Axis::Horizontal => Dimensions {
            width: Size::Points(1.0),
            height: Size::Points(20.0),
        },
    };
    Primitive::from(DivProps {
        sizing: Sizing {
            size,
            shrink: 0.0,
            ..Sizing::default()
        },
        look: Look {
            base: Style {
                fill: Some(Color::Border),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    })
}

/// Free room that pushes what follows it to the end of its parent.
pub fn spacer<A>() -> Primitive<A> {
    Primitive::from(DivProps {
        sizing: Sizing {
            grow: 1.0,
            ..Sizing::default()
        },
        ..DivProps::default()
    })
}
