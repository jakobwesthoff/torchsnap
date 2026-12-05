// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Facts, label and value pairs, and the status line.

use super::{flex, line_text};
use crate::primitives::{Sizing, TimeProps};
use crate::text::Line;
use crate::tokens::{Align, Axis, Color, TextSize, TimeStyle, Weight};
use crate::{Dimensions, Primitive, Size, Space};

/// How tall one fact is as a row, and as a cell.
pub const FACT_ROW_HEIGHT: f32 = 20.0;
pub const FACT_CELL_HEIGHT: f32 = 38.0;

/// The size of the facts on a settings page, the size of a settings row's
/// secondary line. Next to the rows, facts in the launcher's base size
/// would read as a second set of titles.
pub const STATS_TEXT_SIZE: TextSize = TextSize::Sm;

/// The width of one fact as a cell, and the space between the cells.
pub const FACT_CELL_WIDTH: f32 = 128.0;
pub const FACT_COLUMN_GAP: f32 = 24.0;
pub const FACT_ROW_GAP: f32 = 12.0;

/// One fact: what it is, and its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Fact {
    pub label: Line,
    pub value: FactValue,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FactValue {
    Text(Line),
    /// A point in time, written relative to now and kept current.
    Time {
        unix_seconds: i64,
    },
}

/// How a list of facts lays out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FactsLayout {
    /// One fact a row, the label before its value.
    #[default]
    Rows,
    /// Cells of a label over its value, as many to a line as fit: the
    /// footer of a detail pane.
    Cells,
}

/// `facts` laid out as `layout` says, with `size` as the base size of
/// their text.
pub fn facts<A>(facts: Vec<Fact>, layout: FactsLayout, size: TextSize) -> Primitive<A> {
    match layout {
        FactsLayout::Rows => {
            let rows = facts.into_iter().map(|fact| fact_row(fact, size)).collect();
            let mut column = flex(Axis::Vertical, 0.0, rows);
            column.layout.align = Align::Stretch;
            Primitive::from(column)
        }
        FactsLayout::Cells => {
            let cells = facts
                .into_iter()
                .map(|fact| fact_cell(fact, size))
                .collect();
            let mut grid = flex(Axis::Horizontal, FACT_COLUMN_GAP, cells);
            grid.layout.align = crate::tokens::Align::Start;
            grid.layout.wrap = true;
            grid.layout.row_gap = Some(Space::Points(FACT_ROW_GAP));
            Primitive::from(grid)
        }
    }
}

fn value<A>(value: FactValue, size: TextSize) -> Primitive<A> {
    match value {
        FactValue::Text(text) => line_text(&text, size, Weight::Regular, Color::Text),
        FactValue::Time { unix_seconds } => Primitive::from(TimeProps {
            unix_seconds,
            style: TimeStyle::Relative,
            size,
            weight: Weight::Regular,
            family: Default::default(),
            color: Color::Text,
            color_in: Default::default(),
        }),
    }
}

/// The label, then the value, both in `size`, the value taking the rest of
/// the row and ending in an ellipsis when it does not fit.
fn fact_row<A>(fact: Fact, size: TextSize) -> Primitive<A> {
    let mut label = flex(
        Axis::Horizontal,
        0.0,
        vec![line_text(
            &fact.label,
            size,
            Weight::Regular,
            Color::TextSecondary,
        )],
    );
    label.sizing.shrink = 0.0;
    let label = Primitive::from(label);
    let mut value_box = flex(Axis::Horizontal, 0.0, vec![value(fact.value, size)]);
    value_box.sizing.grow = 1.0;
    value_box.sizing.min.width = Size::Points(0.0);
    let mut row = flex(
        Axis::Horizontal,
        8.0,
        vec![label, Primitive::from(value_box)],
    );
    row.sizing.size.height = Size::Points(FACT_ROW_HEIGHT);
    Primitive::from(row)
}

/// The label in a caption size one step below `size`, over the value in
/// `size`.
fn fact_cell<A>(fact: Fact, size: TextSize) -> Primitive<A> {
    let label = line_text(
        &fact.label,
        caption_size(size),
        Weight::Regular,
        Color::TextSecondary,
    );
    let mut cell = flex(Axis::Vertical, 2.0, vec![label, value(fact.value, size)]);
    cell.layout.align = Align::Start;
    cell.sizing = Sizing {
        size: Dimensions {
            width: Size::Points(FACT_CELL_WIDTH),
            height: Size::Auto,
        },
        max: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Auto,
        },
        ..Sizing::default()
    };
    Primitive::from(cell)
}

/// The size of a cell's label over a value in `size`. The sizes the facts
/// are set in are `Base` (a view) and `Sm` (a settings page), which give
/// the `Sm` and `Xs` labels. The others step down by one, to the smallest.
fn caption_size(size: TextSize) -> TextSize {
    match size {
        TextSize::ThreeXl => TextSize::TwoXl,
        TextSize::TwoXl => TextSize::Xl,
        TextSize::Xl => TextSize::Lg,
        TextSize::Lg => TextSize::Base,
        TextSize::Base | TextSize::Md => TextSize::Sm,
        TextSize::Sm => TextSize::Xs,
        TextSize::Xs | TextSize::TwoXs => TextSize::TwoXs,
    }
}

/// A line of quiet status text, such as "3 items, updated just now", at
/// the bottom of a view. Like [`facts`] it has no padding: the container
/// places it.
pub fn status_line<A>(text: impl Into<Line>) -> Primitive<A> {
    Primitive::from(flex(
        Axis::Horizontal,
        0.0,
        vec![line_text(
            &text.into(),
            TextSize::Sm,
            Weight::Regular,
            Color::TextSecondary,
        )],
    ))
}
