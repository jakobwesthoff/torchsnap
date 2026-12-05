// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list beside the detail of its selected entry.

use super::facts::{Fact, FactsLayout, facts};
use super::frames::divider;
use super::{flex, padding};
use crate::primitives::{DivProps, ImageProps, Sizing};
use crate::tokens::{Align, Axis, Border, Look, Overflow, OverflowMode, Style};
use crate::{Dimensions, Edges, Key, Primitive, Size};

/// The padding of the detail pane around its content.
pub const DETAIL_PADDING: f32 = 16.0;

/// The widest an image in a row of the detail gets, beside a third of the
/// row.
pub const DETAIL_IMAGE_MAX_WIDTH: f32 = 240.0;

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

/// The detail of the selected entry. `key` keeps its scroll offset from
/// tree to tree; a new entry's detail takes a new key and starts at the
/// top. `facts` stand in a footer under the content, out of its scrolling.
#[derive(Debug, Clone, PartialEq)]
pub struct Detail<A> {
    pub key: Key,
    pub content: Vec<Primitive<A>>,
    pub facts: Vec<Fact>,
}

/// `list` at its `share` of the width beside `detail`, which takes the
/// rest. The detail scrolls from the search field with Ctrl+D and Ctrl+U.
pub fn split<A>(list: Primitive<A>, detail: Detail<A>, share: Share) -> Primitive<A> {
    let list_pane = Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(share.fraction()),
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
        children: vec![list],
        ..DivProps::default()
    });
    let mut row = flex(Axis::Horizontal, 0.0, vec![list_pane, detail_pane(detail)]);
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

/// The detail: its content scrolling above the facts footer, with the
/// divider to the list as its left border.
fn detail_pane<A>(detail: Detail<A>) -> Primitive<A> {
    let mut content = flex(Axis::Vertical, 12.0, detail.content);
    content.key = Some(detail.key);
    content.layout.align = Align::Stretch;
    content.layout.padding = padding(DETAIL_PADDING, DETAIL_PADDING, DETAIL_PADDING, 0.0);
    content.overflow = Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Auto,
    };
    content.scroll_from_field = true;
    content.sizing.grow = 1.0;
    content.sizing.min.height = Size::Points(0.0);

    let mut parts = vec![Primitive::from(content)];
    if detail.facts.is_empty() {
        // The room the footer would take, so the content ends above the
        // pane's edge as it does with facts.
        parts.push(Primitive::from(DivProps {
            sizing: Sizing {
                size: Dimensions {
                    width: Size::Auto,
                    height: Size::Points(DETAIL_PADDING),
                },
                shrink: 0.0,
                ..Sizing::default()
            },
            ..DivProps::default()
        }));
    } else {
        let mut footer = flex(
            Axis::Vertical,
            12.0,
            vec![
                divider(Axis::Vertical),
                facts(detail.facts, FactsLayout::Cells),
            ],
        );
        footer.layout.align = Align::Stretch;
        footer.layout.padding = padding(DETAIL_PADDING, DETAIL_PADDING, 12.0, DETAIL_PADDING);
        footer.sizing.shrink = 0.0;
        parts.push(Primitive::from(footer));
    }

    let mut pane = flex(Axis::Vertical, 0.0, parts);
    pane.layout.align = Align::Stretch;
    pane.sizing.grow = 1.0;
    pane.sizing.min.width = Size::Points(0.0);
    pane.overflow = hidden();
    pane.look = Look {
        base: Style {
            border: Edges {
                left: Some(Border::Subtle),
                ..Edges::default()
            },
            ..Style::default()
        },
        ..Look::default()
    };
    Primitive::from(pane)
}

/// An image in a row of the detail: a third of the row, at most
/// `DETAIL_IMAGE_MAX_WIDTH`, in a 4:3 box at the top of the row.
pub fn detail_image<A>(image: ImageProps) -> Primitive<A> {
    Primitive::from(DivProps {
        sizing: Sizing {
            size: Dimensions {
                width: Size::Fraction(1.0 / 3.0),
                height: Size::Auto,
            },
            max: Dimensions {
                width: Size::Points(DETAIL_IMAGE_MAX_WIDTH),
                height: Size::Auto,
            },
            shrink: 0.0,
            aspect: Some(4.0 / 3.0),
            ..Sizing::default()
        },
        overflow: hidden(),
        children: vec![Primitive::from(image)],
        ..DivProps::default()
    })
}
