// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list entry: one selectable row of a list, with an icon, a title, a
//! subtitle and accessories at its end. The host draws every search result
//! with it, and a gadget's list rows are the same entry.

use super::frames::selection_edge;
use super::{badge, fixed, flex, line_text, padding};
use crate::primitives::{ActionableProps, IconProps, Sizing, TextProps, TimeProps};
use crate::text::{Block, Line};
use crate::tokens::{Axis, Color, IconSize, Scale, TextSize, TimeStyle, Weight};
use crate::{Actions, Dimensions, Icon, Key, Primitive, Size};

/// The room of a list entry's icon: the icon stands centred in a square of
/// this side.
pub const ENTRY_ICON_BOX: f32 = 36.0;

/// How many lines an entry's subtitle takes, and so how tall the entry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntrySize {
    /// One line of subtitle.
    #[default]
    Single,
    Double,
    Triple,
}

impl EntrySize {
    /// The entry's height in points: 56 for one line of subtitle, 20 more
    /// for each further line.
    pub const fn height(self) -> f32 {
        match self {
            EntrySize::Single => 56.0,
            EntrySize::Double => 76.0,
            EntrySize::Triple => 96.0,
        }
    }

    const fn subtitle_lines(self) -> u16 {
        match self {
            EntrySize::Single => 1,
            EntrySize::Double => 2,
            EntrySize::Triple => 3,
        }
    }
}

/// What an entry shows at its end, after the title.
#[derive(Debug, Clone, PartialEq)]
pub enum Accessory {
    Text(Line),
    /// A point in time, written relative to now and kept current.
    Time {
        unix_seconds: i64,
    },
    Badge {
        label: Line,
        scale: Scale,
    },
    Icon(Icon),
}

/// One entry of a list. `key` names the entry among its siblings and keeps
/// its selection from tree to tree.
#[derive(Debug, Clone, PartialEq)]
pub struct ListEntry<A> {
    pub key: Key,
    pub title: Line,
    pub icon: Option<Icon>,
    pub subtitle: Option<Line>,
    pub size: EntrySize,
    pub accessories: Vec<Accessory>,
    pub actions: Actions<A>,
    /// UTF-16 offsets of the title to highlight, such as the query's
    /// matches.
    pub highlights: Vec<u32>,
}

impl<A> ListEntry<A> {
    /// An entry with a title and nothing else.
    pub fn new(key: impl Into<Key>, title: Line) -> Self {
        Self {
            key: key.into(),
            title,
            icon: None,
            subtitle: None,
            size: EntrySize::default(),
            accessories: Vec::new(),
            actions: Actions::new(),
            highlights: Vec::new(),
        }
    }
}

/// The tree of `entry`: an actionable around a row whose left edge turns
/// into the accent bar and whose fill into the selection while it is
/// selected.
pub fn list_entry<A>(entry: ListEntry<A>) -> Primitive<A> {
    let mut children = Vec::new();
    if let Some(icon) = entry.icon {
        children.push(icon_box(icon));
    }
    children.push(texts(
        &entry.title,
        entry.highlights,
        entry.subtitle.as_ref(),
        entry.size,
    ));
    if !entry.accessories.is_empty() {
        let accessories = entry.accessories.into_iter().map(accessory).collect();
        let mut end = flex(Axis::Horizontal, 8.0, accessories);
        end.sizing.shrink = 0.0;
        children.push(Primitive::from(end));
    }

    let mut row = flex(Axis::Horizontal, 12.0, children);
    // The 2 px edge is part of the 12 px left inset, so the icon stands
    // where it does with or without the bar.
    row.layout.padding = padding(10.0, 20.0, 0.0, 0.0);
    row.sizing = Sizing {
        size: Dimensions {
            width: Size::Auto,
            height: Size::Points(entry.size.height()),
        },
        ..Sizing::default()
    };
    row.look = selection_edge();

    Primitive::from(ActionableProps {
        key: entry.key,
        label: entry.title,
        actions: entry.actions,
        disabled: false,
        child: Primitive::from(row),
    })
}

fn icon_box<A>(icon: Icon) -> Primitive<A> {
    let glyph = Primitive::from(IconProps {
        icon,
        size: IconSize::Lg,
        color: Color::Text,
        color_in: Default::default(),
        label: None,
    });
    let mut frame = flex(Axis::Horizontal, 0.0, vec![glyph]);
    frame.layout.justify = crate::tokens::Justify::Center;
    frame.sizing = fixed(Size::Points(ENTRY_ICON_BOX), Size::Points(ENTRY_ICON_BOX));
    Primitive::from(frame)
}

/// The title over the subtitle. The column takes the room the icon and
/// the accessories leave, and may get narrower than its text, which then
/// ends in an ellipsis.
fn texts<A>(
    title: &Line,
    highlights: Vec<u32>,
    subtitle: Option<&Line>,
    size: EntrySize,
) -> Primitive<A> {
    let mut lines = vec![Primitive::from(TextProps {
        text: Block::from(title.clone()),
        size: TextSize::Base,
        max_lines: Some(1),
        highlights,
        ..TextProps::default()
    })];
    if let Some(subtitle) = subtitle {
        lines.push(Primitive::from(TextProps {
            text: Block::from(subtitle.clone()),
            size: TextSize::Sm,
            color: Color::TextSecondary,
            max_lines: Some(size.subtitle_lines()),
            ..TextProps::default()
        }));
    }
    let mut column = flex(Axis::Vertical, 0.0, lines);
    column.layout.align = crate::tokens::Align::Stretch;
    column.sizing.grow = 1.0;
    column.sizing.min.width = Size::Points(0.0);
    Primitive::from(column)
}

fn accessory<A>(accessory: Accessory) -> Primitive<A> {
    match accessory {
        Accessory::Text(text) => {
            line_text(&text, TextSize::Sm, Weight::Regular, Color::TextSecondary)
        }
        Accessory::Time { unix_seconds } => Primitive::from(TimeProps {
            unix_seconds,
            style: TimeStyle::Relative,
            size: TextSize::Sm,
            weight: Weight::Regular,
            family: Default::default(),
            color: Color::TextSecondary,
            color_in: Default::default(),
        }),
        Accessory::Badge { label, scale } => badge(&label, scale),
        Accessory::Icon(icon) => Primitive::from(IconProps {
            icon,
            size: IconSize::Sm,
            color: Color::TextSecondary,
            color_in: Default::default(),
            label: None,
        }),
    }
}
