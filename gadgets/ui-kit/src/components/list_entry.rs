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

/// The size of a list entry's icon. A Heroicon, an emoji and a picture all
/// fill the icon box, and the launcher decodes a result row's picture at
/// this size's side.
pub const ENTRY_ICON_SIZE: IconSize = IconSize::Xl;

/// How far an entry's icon box stands from the entry's left edge. A
/// section header of a list starts its title here, above the icons.
pub const ENTRY_INSET: f32 = 12.0;

/// How tall an entry is and how many lines its subtitle takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntrySize {
    /// One line of subtitle.
    #[default]
    Single,
    Double,
    Triple,
    /// One line of subtitle in a lower row, for a dense list such as a
    /// history. The icon box keeps its side, so 4 points stay above and
    /// below it.
    Compact,
}

impl EntrySize {
    /// The entry's height in points: 56 for one line of subtitle, 20 more
    /// for each further line, and 44 for a compact entry.
    pub const fn height(self) -> f32 {
        match self {
            EntrySize::Single => 56.0,
            EntrySize::Double => 76.0,
            EntrySize::Triple => 96.0,
            EntrySize::Compact => 44.0,
        }
    }

    const fn subtitle_lines(self) -> u16 {
        match self {
            EntrySize::Single | EntrySize::Compact => 1,
            EntrySize::Double => 2,
            EntrySize::Triple => 3,
        }
    }
}

/// The text sizes of an entry's title and subtitle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EntryText {
    /// The title in `base`, the subtitle in `sm`.
    #[default]
    Regular,
    /// The title in `sm`, the subtitle in `xs`, so more of a long title
    /// fits the row.
    Small,
}

impl EntryText {
    const fn sizes(self) -> (TextSize, TextSize) {
        match self {
            EntryText::Regular => (TextSize::Base, TextSize::Sm),
            EntryText::Small => (TextSize::Sm, TextSize::Xs),
        }
    }
}

/// The line under an entry's title, set in the subtitle's text size and the
/// secondary text colour.
#[derive(Debug, Clone, PartialEq)]
pub enum Subtitle {
    /// A text, on as many lines as the entry's size gives it.
    Text(Line),
    /// A point in time, written relative to now and kept current, as
    /// `Accessory::Time` writes it at the entry's end. A list whose rows
    /// are told apart by when they happened, such as a history, puts the
    /// time here, and the title keeps the room an accessory would take.
    Time { unix_seconds: i64 },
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
    /// Drawn at `ENTRY_ICON_SIZE` in the secondary text colour, which
    /// tints a Heroicon.
    pub icon: Option<Icon>,
    pub subtitle: Option<Subtitle>,
    pub size: EntrySize,
    pub text: EntryText,
    pub accessories: Vec<Accessory>,
    pub actions: Actions<A>,
    /// UTF-16 offsets of the title to highlight, such as the query's
    /// matches. The entry sorts them and drops repeats.
    pub title_highlights: Vec<u32>,
    /// UTF-16 offsets of a text subtitle to highlight, sorted and without
    /// repeats as the title's. A time subtitle has nothing to match and
    /// ignores them.
    pub subtitle_highlights: Vec<u32>,
    /// What the launcher's search field shows while the entry is selected,
    /// such as the expression of a history row. See
    /// `ActionableProps::query_preview`.
    pub query_preview: Option<Line>,
}

impl<A> ListEntry<A> {
    /// An entry with a title and nothing else.
    pub fn new(key: impl Into<Key>, title: impl Into<Line>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            icon: None,
            subtitle: None,
            size: EntrySize::default(),
            text: EntryText::default(),
            accessories: Vec::new(),
            actions: Actions::new(),
            title_highlights: Vec::new(),
            subtitle_highlights: Vec::new(),
            query_preview: None,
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
    // The host builds its result rows with this entry from offsets of
    // its matcher and of gadgets, and no check reads those trees, so the
    // entry brings them into the strictly ascending order a text takes.
    let ascending = |mut offsets: Vec<u32>| {
        offsets.sort_unstable();
        offsets.dedup();
        offsets
    };
    children.push(texts(
        &entry.title,
        ascending(entry.title_highlights),
        entry.subtitle.as_ref(),
        ascending(entry.subtitle_highlights),
        entry.size,
        entry.text,
    ));
    if !entry.accessories.is_empty() {
        let accessories = entry.accessories.into_iter().map(accessory).collect();
        let mut end = flex(Axis::Horizontal, 8.0, accessories);
        end.sizing.shrink = 0.0;
        children.push(Primitive::from(end));
    }

    let mut row = flex(Axis::Horizontal, 12.0, children);
    // The 2 px edge is part of the left inset, so the icon stands where it
    // does with or without the bar.
    row.layout.padding = padding(ENTRY_INSET - 2.0, 20.0, 0.0, 0.0);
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
        query_preview: entry.query_preview,
        child: Primitive::from(row),
    })
}

fn icon_box<A>(icon: Icon) -> Primitive<A> {
    let glyph = Primitive::from(IconProps {
        icon,
        size: ENTRY_ICON_SIZE,
        color: Color::TextSecondary,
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
    title_highlights: Vec<u32>,
    subtitle: Option<&Subtitle>,
    subtitle_highlights: Vec<u32>,
    size: EntrySize,
    text: EntryText,
) -> Primitive<A> {
    let (title_size, subtitle_size) = text.sizes();
    let mut lines = vec![Primitive::from(TextProps {
        text: Block::from(title.clone()),
        size: title_size,
        max_lines: Some(1),
        highlights: title_highlights,
        ..TextProps::default()
    })];
    match subtitle {
        Some(Subtitle::Text(subtitle)) => lines.push(Primitive::from(TextProps {
            text: Block::from(subtitle.clone()),
            size: subtitle_size,
            color: Color::TextSecondary,
            max_lines: Some(size.subtitle_lines()),
            highlights: subtitle_highlights,
            ..TextProps::default()
        })),
        Some(Subtitle::Time { unix_seconds }) => {
            lines.push(relative_time(*unix_seconds, subtitle_size));
        }
        None => {}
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
        Accessory::Time { unix_seconds } => relative_time(unix_seconds, TextSize::Sm),
        Accessory::Badge { label, scale } => badge(label, scale),
        Accessory::Icon(icon) => Primitive::from(IconProps {
            icon,
            size: IconSize::Sm,
            color: Color::TextSecondary,
            color_in: Default::default(),
            label: None,
        }),
    }
}

fn relative_time<A>(unix_seconds: i64, size: TextSize) -> Primitive<A> {
    Primitive::from(TimeProps {
        unix_seconds,
        style: TimeStyle::Relative,
        size,
        weight: Weight::Regular,
        family: Default::default(),
        color: Color::TextSecondary,
        color_in: Default::default(),
    })
}
