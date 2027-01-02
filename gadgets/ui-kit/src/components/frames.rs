// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What holds and separates other content: the card of an inline view, a
//! titled group, a column, a scroll area, the dividers and a spacer.

use super::{flex, line_text, padding};
use crate::primitives::{DivProps, Sizing};
use crate::text::Line;
use crate::tokens::{
    Align, Axis, BorderSides, Color, Look, Overflow, OverflowMode, Radius, Step, Style, TextSize,
    Weight,
};
use crate::{Dimensions, Edges, Key, Primitive, Size, Space};

/// The card's least and greatest height: an inline view above the search
/// results is never shorter or taller.
pub const MIN_CARD_HEIGHT: f32 = 56.0;
pub const MAX_CARD_HEIGHT: f32 = 140.0;

/// The room of a group's title above its body.
pub const GROUP_TITLE_HEIGHT: f32 = 22.0;

/// The card around an inline view: as wide as the list, `MIN_CARD_HEIGHT`
/// to `MAX_CARD_HEIGHT` high, with `child` centred in it. A child taller
/// than the card keeps its start and the card cuts its end. Inside an
/// actionable it marks the selection as a list entry does.
pub fn card<A>(child: Primitive<A>) -> Primitive<A> {
    // Free room on both sides centres a short child. A tall one leaves no
    // room, and its box does not shrink, so it runs past the bottom edge,
    // where the clip takes it. A centred column would cut both ends.
    let mut holder = flex(Axis::Vertical, 0.0, vec![child]);
    holder.layout.align = Align::Stretch;
    holder.sizing.shrink = 0.0;
    let mut frame = flex(
        Axis::Vertical,
        0.0,
        vec![spacer(), Primitive::from(holder), spacer()],
    );
    frame.layout.align = Align::Stretch;
    // The 2 px edge is part of the 16 px left inset.
    frame.layout.padding = padding(14.0, 16.0, 12.0, 12.0);
    frame.sizing = Sizing {
        size: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Auto,
        },
        min: Dimensions {
            width: Size::Auto,
            height: Size::Points(MIN_CARD_HEIGHT),
        },
        max: Dimensions {
            width: Size::Auto,
            height: Size::Points(MAX_CARD_HEIGHT),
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

/// The path of the node a card's child is the first child of, for a card
/// whose own path is `card`. A host that indexed the child as a tree of
/// its own names its nodes from `/#0` or its root's key, so an owner that
/// draws a card around such a tree strips this prefix to find the host's
/// path of a node.
pub fn card_child_parent(card: &str) -> String {
    // The child's box stands between the two spacers.
    crate::path::child(card, None, 1)
}

/// The look of a selectable frame: a clear 2 px left edge that turns into
/// the accent bar, and the selection fill, while the frame is selected.
pub(super) fn selection_edge() -> Look {
    Look {
        base: Style {
            border: Some(Color::Clear),
            border_sides: Some(BorderSides::LEFT),
            border_width: Some(2.0),
            ..Style::default()
        },
        selected: Some(Style {
            fill: Some(Color::Selection),
            border: Some(Color::Accent(Step::of(9))),
            ..Style::default()
        }),
        ..Look::default()
    }
}

/// A group: `children` in a rounded, bordered body with a hairline between
/// each two, under `title` when it has one.
pub fn group<A>(title: Option<Line>, children: Vec<Primitive<A>>) -> Primitive<A> {
    let mut rows = Vec::with_capacity(children.len() * 2);
    for (index, child) in children.into_iter().enumerate() {
        if index > 0 {
            rows.push(horizontal_divider());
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
            border: Some(Color::Border),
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
            &title,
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

/// A horizontal 1 px line across the width of a column, between two of its
/// children.
pub fn horizontal_divider<A>() -> Primitive<A> {
    hairline(Dimensions {
        width: Size::Fraction(1.0),
        height: Size::Points(1.0),
    })
}

/// A vertical 1 px line between two children of a row, as high as a line
/// of body text.
pub fn vertical_divider<A>() -> Primitive<A> {
    hairline(Dimensions {
        width: Size::Points(1.0),
        height: Size::Points(20.0),
    })
}

fn hairline<A>(size: Dimensions<Size>) -> Primitive<A> {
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

/// Children one above the other, each as wide as the column.
#[derive(Debug, Clone, PartialEq)]
pub struct Column<A> {
    /// The points between two children.
    pub gap: f32,
    /// The points between the children and the column's edges.
    pub padding: Edges<f32>,
    pub children: Vec<Primitive<A>>,
    /// The column takes the free height of its parent and may get shorter
    /// than its content, so a list, grid or scroll area in it, which takes
    /// its height from its parent, gets the room the other children leave.
    /// As a view's root, its parent is the view, at most the view area tall.
    pub fill: bool,
}

impl<A> Column<A> {
    /// `children` without a gap or padding, as tall as their content.
    pub fn new(children: Vec<Primitive<A>>) -> Self {
        Self {
            gap: 0.0,
            padding: Edges::default(),
            children,
            fill: false,
        }
    }
}

/// The tree of `column`.
pub fn column<A>(column: Column<A>) -> Primitive<A> {
    let Column {
        gap,
        padding,
        children,
        fill,
    } = column;
    let mut column = flex(Axis::Vertical, gap, children);
    column.layout.align = Align::Stretch;
    column.layout.padding = padding.map(Space::Points);
    if fill {
        column.sizing.grow = 1.0;
        // A least height of 0 lets the parent hold the column to the
        // parent's height, so a list, grid or scroll area in it gets the
        // overflow instead of the parent cutting it.
        column.sizing.min.height = Size::Points(0.0);
    }
    Primitive::from(column)
}

/// `content` in a view that takes the launcher's whole view area, however
/// little it holds (ADR 127). Without it a view is as tall as its content.
///
/// It is shorthand for a plain `div` and nothing else, so you can write that
/// `div` yourself. It sets:
///
/// - `layout.axis` to vertical, so `content` starts at the top,
/// - `layout.align` to stretch, so `content` is as wide as the view,
/// - `sizing.min.height` to 100 %, which asks for the whole view area.
///
/// Torchsnap reads that least height on the view's root only, so the `div`
/// belongs there. Further inside a tree it does not get the launcher's area.
///
/// `content` fills the area only if it grows, as a
/// [`list_with_detail`](super::list_with_detail()) does and a
/// [`column`](column()) with `fill`. Other content stays at the top.
pub fn whole_view_area<A>(content: Primitive<A>) -> Primitive<A> {
    let mut area = flex(Axis::Vertical, 0.0, vec![content]);
    area.layout.align = Align::Stretch;
    area.sizing.min.height = Size::Fraction(1.0);
    Primitive::from(area)
}

/// `children` in a column under `key` that takes the free height of its
/// parent and scrolls vertically, its children as wide as it is. It is
/// not marked for the search field: a view's author marks the one area
/// Ctrl+D and Ctrl+U scroll with
/// [`scrolled_by_search_field`](Primitive::scrolled_by_search_field), which
/// has an example, so a view may hold several areas. `key` keeps its scroll
/// offset from tree to tree; a new key starts at the top.
pub fn scroll_area<A>(key: impl Into<Key>, children: Vec<Primitive<A>>) -> Primitive<A> {
    let mut area = flex(Axis::Vertical, 0.0, children);
    area.key = Some(key.into());
    area.layout.align = Align::Stretch;
    area.sizing.grow = 1.0;
    // Without it the area would grow to its content's height, and its
    // parent would cut the overflow instead of the area scrolling it.
    area.sizing.min.height = Size::Points(0.0);
    area.overflow = Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Auto,
    };
    Primitive::from(area)
}
