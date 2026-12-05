// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list beside the detail of its selected row.

use super::feedback::placeholder_detail;
use super::{EntrySize, flex, list};
use crate::primitives::{DivProps, Section, Sizing};
use crate::text::Line;
use crate::tokens::{Align, Axis, Color, Look, Overflow, OverflowMode, Style};
use crate::{Dimensions, Edges, Key, Primitive, RowSource, Size};

/// The room a detail leaves between its content and the pane's edges, as
/// the clipboard history lays its detail out.
pub const DETAIL_PADDING: f32 = 16.0;

/// How much of the width the list takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Share {
    Third,
    #[default]
    TwoFifths,
    Half,
}

impl Share {
    const fn fraction(self) -> f32 {
        match self {
            Share::Third => 1.0 / 3.0,
            Share::TwoFifths => 0.4,
            Share::Half => 0.5,
        }
    }
}

/// A `list` of `rows` beside the detail of the selected row. `key`,
/// `label`, `size`, `rows` and `sections` are the list's, as `list` takes
/// them: `key` names the list's excerpt and keeps its scroll offset, and
/// `rows` is built rows (`vec.into()`) or a [`RowSource`].
#[derive(Debug, Clone, PartialEq)]
pub struct ListWithDetail<A> {
    pub key: Key,
    pub label: Line,
    pub size: EntrySize,
    pub rows: RowSource<Primitive<A>>,
    pub sections: Vec<Section>,
    /// The list's share of the width; the detail takes the rest.
    pub share: Share,
    /// `None` while it is on its way or nothing is selected: the pane
    /// shows the placeholder.
    pub detail: Option<Primitive<A>>,
}

/// The list at its share of the width, and the detail over the rest of
/// the width and the whole height, behind the divider to the list. The
/// detail is the gadget's to lay out: the pane adds no padding, clips, and
/// stretches the detail over its whole area.
pub fn list_with_detail<A>(view: ListWithDetail<A>) -> Primitive<A> {
    let list_pane = Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(view.share.fraction()),
                height: Size::Auto,
            },
            shrink: 0.0,
            ..Sizing::default()
        },
        overflow: hidden(),
        layout: crate::primitives::Layout {
            axis: Axis::Vertical,
            ..Default::default()
        },
        children: vec![list(
            view.key,
            view.label,
            view.size,
            view.rows,
            view.sections,
        )],
        ..DivProps::default()
    });
    let mut row = flex(
        Axis::Horizontal,
        0.0,
        vec![list_pane, detail_pane(view.detail)],
    );
    row.layout.align = Align::Stretch;
    row.sizing.grow = 1.0;
    row.sizing.min.height = Size::Points(0.0);
    Primitive::from(row)
}

fn hidden() -> Overflow {
    Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Hidden,
    }
}

/// The pane right of the list: `detail` over all of it, or the
/// placeholder without one, with the divider to the list as its left
/// border.
fn detail_pane<A>(detail: Option<Primitive<A>>) -> Primitive<A> {
    let shown = match detail {
        Some(detail) => filling(detail),
        None => placeholder_detail(),
    };
    // A column whose children stretch across it, so the detail gets the
    // full width; `filling` gives it the full height.
    let mut pane = flex(Axis::Vertical, 0.0, vec![shown]);
    pane.layout.align = Align::Stretch;
    pane.sizing.grow = 1.0;
    pane.sizing.min.width = Size::Points(0.0);
    pane.overflow = hidden();
    pane.look = Look {
        base: Style {
            border: Edges {
                left: Some(Color::Divider),
                ..Edges::default()
            },
            ..Style::default()
        },
        ..Look::default()
    };
    Primitive::from(pane)
}

/// `detail` taking the pane's whole height. Its own `min.height` of 0 lets
/// the pane hold it to the pane's height, so a scroll area inside it gets
/// the overflow instead of the pane cutting it. A detail that is no `div`
/// stands in a column of its own that does so.
fn filling<A>(detail: Primitive<A>) -> Primitive<A> {
    let mut frame = match detail {
        Primitive::Div(div) => *div,
        other => {
            let mut frame = flex(Axis::Vertical, 0.0, vec![other]);
            frame.layout.align = Align::Stretch;
            frame
        }
    };
    frame.sizing.grow = 1.0;
    frame.sizing.min.height = Size::Points(0.0);
    Primitive::from(frame)
}
