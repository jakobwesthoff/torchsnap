// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Long text: a text of any length shown a line at a time, in the normal or
//! the monospaced font, so only the lines in view cost anything. `code`
//! draws its lines through the same list.

use super::{CODE_LINE_HEIGHT, flex, padding};
use crate::primitives::{TextProps, VirtualListProps};
use crate::text::{Block, Line};
use crate::tokens::{Axis, Family, TextSize};
use crate::{Key, Primitive, RowSource, Size};

/// The space between a line and the sides of its area.
pub(super) const LINE_INSET: f32 = 12.0;

/// A long text as lines.
#[derive(Debug, Clone, PartialEq)]
pub struct LongText {
    /// Keeps the text's scroll offset from tree to tree.
    pub key: Key,
    /// One string a line. A line break inside a string is drawn as a space.
    pub lines: RowSource<String>,
    /// The font of the lines, the normal one unless set.
    pub family: Family,
}

impl LongText {
    /// `text` as lines in the normal font, one line to each line break.
    ///
    /// A [`Block`] holds at most `MAX_BLOCK_CHARS` characters, so a longer text
    /// goes in through [`LongText::from_lines`].
    pub fn new(key: impl Into<Key>, text: impl Into<Block>) -> Self {
        let lines: RowSource<String> = text.into().split('\n').map(str::to_owned).collect();
        Self::from_lines(key, lines)
    }

    /// `lines` in the normal font. A [`RowSource`] builds only the lines the
    /// view asks for, so a log or a file is never held as a whole: the text
    /// has no bound but the lines in view.
    pub fn from_lines(key: impl Into<Key>, lines: impl Into<RowSource<String>>) -> Self {
        Self {
            key: key.into(),
            lines: lines.into(),
            family: Family::default(),
        }
    }
}

/// The tree of `long_text`, which has no label.
///
/// Each line is a row of a `virtual_list` whose rows scroll sideways
/// together and are read, not chosen, as in `code`. The list holds every
/// line, and the SDK cuts a long one to the excerpt the host asks for, as
/// for any list. A source of lines builds only the rows of that excerpt.
/// The text does not wrap: a list has rows of one height, which a wrapped
/// text does not have.
pub fn long_text<A>(text: LongText) -> Primitive<A> {
    let LongText { key, lines, family } = text;
    line_list(key, family, lines)
}

/// The `virtual_list` of `lines` in `family`, shared by `long_text` and
/// unwrapped `code`.
pub(super) fn line_list<A>(key: Key, family: Family, lines: RowSource<String>) -> Primitive<A> {
    Primitive::from(VirtualListProps {
        key,
        label: Line::default(),
        row_height: CODE_LINE_HEIGHT,
        section_height: None,
        total: lines.len_u32(),
        offset: 0,
        rows: rows_of(lines, family),
        sections: Vec::new(),
        placeholder: line_row("", family),
        scroll_x: true,
        reading: true,
        active: false,
    })
}

/// The rows of `lines`. A source stays one, so a view call builds no row
/// the excerpt does not send.
fn rows_of<A>(lines: RowSource<String>, family: Family) -> RowSource<Primitive<A>> {
    if !lines.is_source() {
        return lines
            .into_rows()
            .iter()
            .map(|line| line_row(line, family))
            .collect();
    }
    RowSource::new(lines.len(), move |range| {
        lines
            .clone()
            .into_range(range)
            .iter()
            .map(|line| line_row(line, family))
            .collect()
    })
}

/// One line in its row, inset from the area's sides and whole: the list
/// scrolls sideways to a long one.
fn line_row<A>(line: &str, family: Family) -> Primitive<A> {
    let line = line.replace(['\n', '\r'], " ");
    let text = Primitive::from(TextProps {
        text: Block::sanitized(&line),
        size: size_of(family),
        family,
        wrap: false,
        ..TextProps::default()
    });
    let mut row = flex(Axis::Horizontal, 0.0, vec![text]);
    row.layout.padding = padding(LINE_INSET, LINE_INSET, 0.0, 0.0);
    row.sizing.size.height = Size::Points(CODE_LINE_HEIGHT);
    Primitive::from(row)
}

/// The text step of a font's lines. Both steps have a line height of at most
/// [`CODE_LINE_HEIGHT`] in the host's theme (16 points for `Sm`, 20 for
/// `Base`), so no line is cut in its row.
pub(super) fn size_of(family: Family) -> TextSize {
    match family {
        Family::Mono => TextSize::Sm,
        Family::Sans => TextSize::Base,
    }
}
