// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What shows that something is under way: progress, a spinner, and the
//! placeholders that stand for content on its way. A placeholder pulses,
//! and the host shows a pulse only after its loading wait, so content that
//! arrives quickly never flashes one.

use super::frames::selection_edge;
use super::list_entry::{ENTRY_ICON_BOX, EntrySize};
use super::{fixed, flex, line_text, padding};
use crate::primitives::{AnimateProps, DivProps, IconProps, Sizing};
use crate::text::Line;
use crate::tokens::{
    Align, Animation, Axis, Color, IconSize, Justify, Look, Overflow, OverflowMode, Radius, Step,
    Style, TextSize, Weight,
};
use crate::{Dimensions, Icon, Primitive, Size};

/// How tall a progress bar's track is, and the space above it under its
/// label.
pub const PROGRESS_BAR_HEIGHT: f32 = 4.0;
pub const PROGRESS_GAP: f32 = 4.0;

/// A div filled with `fill`, rounded by `radius`, sized `width` by
/// `height`.
fn shape<A>(width: Size, height: Size, fill: Color, radius: Radius) -> DivProps<Primitive<A>> {
    DivProps {
        sizing: fixed(width, height),
        look: Look {
            base: Style {
                fill: Some(fill),
                radius: Some(radius),
                ..Style::default()
            },
            ..Look::default()
        },
        ..DivProps::default()
    }
}

/// Progress under an optional `label`: a track filled to `fraction`, or,
/// without one, a bar that slides along the track while the end is not
/// known.
pub fn progress<A>(label: Option<&Line>, fraction: Option<f32>) -> Primitive<A> {
    let fill = match fraction {
        // A fraction that is no number, such as 0/0 for a copy of no
        // bytes, shows nothing done: the host refuses a size of NaN.
        Some(fraction) => Primitive::from(shape(
            Size::Fraction(if fraction.is_finite() {
                fraction.clamp(0.0, 1.0)
            } else {
                0.0
            }),
            Size::Fraction(1.0),
            Color::Accent(Step::of(9)),
            Radius::Full,
        )),
        None => Primitive::from(AnimateProps {
            animation: Animation::Slide,
            child: Primitive::from(shape(
                Size::Fraction(0.4),
                Size::Fraction(1.0),
                Color::Accent(Step::of(9)),
                Radius::Full,
            )),
        }),
    };
    let mut track = shape(
        Size::Fraction(1.0),
        Size::Points(PROGRESS_BAR_HEIGHT),
        Color::Border,
        Radius::Full,
    );
    track.overflow = Overflow {
        x: OverflowMode::Hidden,
        y: OverflowMode::Hidden,
    };
    track.children = vec![fill];
    let track = Primitive::from(track);
    let Some(label) = label else {
        return track;
    };
    let mut column = flex(
        Axis::Vertical,
        PROGRESS_GAP,
        vec![
            line_text(label, TextSize::Sm, Weight::Regular, Color::TextSecondary),
            track,
        ],
    );
    column.layout.align = Align::Stretch;
    Primitive::from(column)
}

/// A spinner: the turning arrows of a task under way.
pub fn spinner<A>() -> Primitive<A> {
    Primitive::from(AnimateProps {
        animation: Animation::Spin,
        child: Primitive::from(IconProps {
            icon: Icon::HeroIcon("arrow-path".into()),
            size: IconSize::Md,
            color: Color::TextSecondary,
            color_in: Default::default(),
            label: None,
        }),
    })
}

// =========================================================
// Placeholders
// =========================================================

fn pulse<A>(child: Primitive<A>) -> Primitive<A> {
    Primitive::from(AnimateProps {
        animation: Animation::Pulse,
        child,
    })
}

fn bar<A>(width: Size, height: f32) -> Primitive<A> {
    Primitive::from(shape(
        width,
        Size::Points(height),
        Color::Placeholder,
        Radius::Sm,
    ))
}

/// The stand-in for a list entry of `size` that has not arrived: its icon
/// box and two bars where the title and the subtitle go. The row takes
/// the look of a selected entry while the selection rests on it; the look
/// stands outside the pulse, so it shows at once and stays still while the
/// shapes inside wait and pulse.
pub fn placeholder_entry<A>(size: EntrySize) -> Primitive<A> {
    let icon = Primitive::from(shape(
        Size::Points(ENTRY_ICON_BOX),
        Size::Points(ENTRY_ICON_BOX),
        Color::Placeholder,
        Radius::Lg,
    ));
    let mut texts = flex(
        Axis::Vertical,
        8.0,
        vec![
            bar(Size::Fraction(0.4), 10.0),
            bar(Size::Fraction(0.25), 8.0),
        ],
    );
    texts.layout.align = Align::Start;
    texts.sizing.grow = 1.0;
    let mut shapes = flex(Axis::Horizontal, 12.0, vec![icon, Primitive::from(texts)]);
    // With the row's 2 point edge, the icon stands where a real entry's does.
    shapes.layout.padding = padding(10.0, 20.0, 0.0, 0.0);
    let mut row = flex(Axis::Vertical, 0.0, vec![pulse(Primitive::from(shapes))]);
    row.layout.align = Align::Stretch;
    row.layout.justify = Justify::Center;
    row.sizing.size.height = Size::Points(size.height());
    row.look = selection_edge();
    Primitive::from(row)
}

/// The key of [`placeholder_rows`], by which a host finds them drawn.
pub const PLACEHOLDER_ROWS_KEY: &str = "placeholder-rows";

/// The stand-in for content of a view that has not arrived, such as the
/// first tree a host waits for: `rows` placeholder entries of `size`, one
/// under the other across the width.
pub fn placeholder_rows<A>(size: EntrySize, rows: usize) -> Primitive<A> {
    let entries = (0..rows).map(|_| placeholder_entry(size)).collect();
    let mut column = flex(Axis::Vertical, 0.0, entries);
    column.key = Some(PLACEHOLDER_ROWS_KEY.into());
    column.layout.align = Align::Stretch;
    Primitive::from(column)
}

/// The stand-in for a grid cell that has not arrived: a square in its
/// middle, half as wide as the cell.
pub fn placeholder_cell<A>() -> Primitive<A> {
    let mut square = shape(
        Size::Fraction(0.5),
        Size::Auto,
        Color::Placeholder,
        Radius::Md,
    );
    square.sizing.aspect = Some(1.0);
    let mut cell = flex(Axis::Horizontal, 0.0, vec![Primitive::from(square)]);
    cell.layout.justify = Justify::Center;
    cell.sizing = Sizing {
        size: Dimensions {
            width: Size::Fraction(1.0),
            height: Size::Fraction(1.0),
        },
        ..Sizing::default()
    };
    pulse(Primitive::from(cell))
}

/// The stand-in for content of unknown shape, such as a picture on its
/// way: a rounded box that fills its parent.
pub fn placeholder_block<A>() -> Primitive<A> {
    pulse(Primitive::from(shape(
        Size::Fraction(1.0),
        Size::Fraction(1.0),
        Color::Placeholder,
        Radius::Md,
    )))
}

/// The stand-in for a detail on its way: lines of text, and facts at the
/// bottom as cells of a label over a value.
pub fn placeholder_detail<A>() -> Primitive<A> {
    let lines = [1.0, 0.92, 0.78, 0.86, 0.4]
        .into_iter()
        .map(|width| bar(Size::Fraction(width), 12.0))
        .collect();
    let mut text = flex(Axis::Vertical, 10.0, lines);
    text.layout.align = Align::Start;
    let cells = (0..3)
        .map(|_| {
            let mut cell = flex(
                Axis::Vertical,
                4.0,
                vec![bar(Size::Points(36.0), 10.0), bar(Size::Points(80.0), 12.0)],
            );
            cell.layout.align = Align::Start;
            cell.sizing.size.width = Size::Points(96.0);
            Primitive::from(cell)
        })
        .collect();
    let facts = flex(Axis::Horizontal, 24.0, cells);
    let mut column = flex(
        Axis::Vertical,
        24.0,
        vec![Primitive::from(text), Primitive::from(facts)],
    );
    column.layout.align = Align::Stretch;
    column.layout.padding = padding(16.0, 16.0, 16.0, 16.0);
    pulse(Primitive::from(column))
}
