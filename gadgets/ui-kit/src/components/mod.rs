// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The shared components: functions that return a tree of primitives, which
//! the host and the gadgets call alike, so both look the same through the
//! same code (`docs/spec/gadget-ui.md`, "Shared components"). The heights
//! a gadget lays out by are constants here, in points.

mod badge;
mod code;
mod collections;
mod controls;
mod facts;
mod feedback;
mod frames;
mod list_entry;
mod list_with_detail;
mod long_text;

pub use badge::{BADGE_HEIGHT, badge};
pub use code::{CODE_LINE_HEIGHT, Code, code};
pub use collections::{Grid, List, SECTION_HEIGHT, grid, list};
pub use controls::{
    BUTTON_HEIGHT, Button, ButtonKind, ButtonSize, Dialog, DialogAction, EmptyState,
    SMALL_BUTTON_HEIGHT, button, dialog, empty_state,
};
pub use facts::{
    FACT_CELL_HEIGHT, FACT_CELL_WIDTH, FACT_COLUMN_GAP, FACT_ROW_GAP, FACT_ROW_HEIGHT, Fact,
    FactValue, Facts, FactsLayout, STATS_TEXT_SIZE, facts, status_line,
};
pub use feedback::{
    PLACEHOLDER_ROWS_KEY, PROGRESS_BAR_HEIGHT, PROGRESS_GAP, placeholder_block, placeholder_cell,
    placeholder_detail, placeholder_entry, placeholder_rows, progress, spinner,
};
pub use frames::{
    Column, GROUP_TITLE_HEIGHT, MAX_CARD_HEIGHT, MIN_CARD_HEIGHT, card, card_child_parent, column,
    group, horizontal_divider, scroll_area, spacer, vertical_divider, whole_view_area,
};
pub use list_entry::{
    Accessory, ENTRY_ICON_BOX, ENTRY_ICON_SIZE, ENTRY_INSET, EntrySize, EntryText, ListEntry,
    Subtitle, list_entry,
};
pub use list_with_detail::{DETAIL_PADDING, ListWithDetail, Share, list_with_detail};
pub use long_text::{LongText, long_text};

use crate::primitives::{DivProps, Layout, Sizing, TextProps};
use crate::text::{Block, Line};
use crate::tokens::{Align, Axis, Color, Family, TextSize, Weight};
use crate::{Dimensions, Edges, Primitive, Size, Space};

// =========================================================
// Building blocks
// =========================================================

// The components build their trees from these few shapes, so each file
// reads as the layout it draws rather than as struct literals.

/// A flex `div` along `axis` with `children`, its cross axis centred.
fn flex<A>(axis: Axis, gap: f32, children: Vec<Primitive<A>>) -> DivProps<Primitive<A>> {
    DivProps {
        layout: Layout {
            axis,
            align: Align::Center,
            gap: Space::Points(gap),
            ..Layout::default()
        },
        children,
        ..DivProps::default()
    }
}

/// Padding of `left`, `right`, `top` and `bottom` points.
fn padding(left: f32, right: f32, top: f32, bottom: f32) -> Edges<Space> {
    Edges {
        top: Space::Points(top),
        right: Space::Points(right),
        bottom: Space::Points(bottom),
        left: Space::Points(left),
    }
}

/// A fixed size of `width` by `height` points that neither grows nor
/// shrinks.
fn fixed(width: Size, height: Size) -> Sizing {
    Sizing {
        size: Dimensions { width, height },
        shrink: 0.0,
        ..Sizing::default()
    }
}

/// A line of text in `size` and `color`, cut to one line.
fn line_text<A>(text: &Line, size: TextSize, weight: Weight, color: Color) -> Primitive<A> {
    Primitive::from(TextProps {
        text: Block::from(text.clone()),
        size,
        weight,
        family: Family::Sans,
        color,
        max_lines: Some(1),
        ..TextProps::default()
    })
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
