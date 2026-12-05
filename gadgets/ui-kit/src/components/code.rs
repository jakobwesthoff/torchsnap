// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Code: a block of monospaced text, drawn a line at a time so a long one
//! costs only the lines in view.

use super::{flex, padding};
use crate::primitives::{TextProps, VirtualListProps};
use crate::text::{Block, Line};
use crate::tokens::{Align, Axis, Family, TextSize};
use crate::{Key, Primitive, Size};

/// How tall one line of code is.
pub const CODE_LINE_HEIGHT: f32 = 20.0;

/// The space between a line of code and the sides of its area.
const CODE_INSET: f32 = 12.0;

/// A block of code.
#[derive(Debug, Clone, PartialEq)]
pub struct Code {
    /// Keeps the code's scroll offset from tree to tree.
    pub key: Key,
    pub text: Block,
    /// The lines wrap at the area's width instead of scrolling sideways.
    pub wrap: bool,
}

impl Code {
    /// `text` as code whose lines do not wrap.
    pub fn new(key: impl Into<Key>, text: impl Into<Block>) -> Self {
        Self {
            key: key.into(),
            text: text.into(),
            wrap: false,
        }
    }
}

/// The tree of `code`, which has no label.
///
/// Unwrapped, each line is a row of a `virtual_list` whose rows scroll
/// sideways together, so only the lines in view are drawn. The list holds
/// every line; the SDK cuts a long one to the excerpt the host asks for, as
/// for any list. Its lines are read, not chosen (`reading`), so the search
/// field's arrows and Return pass it by, and its Ctrl+D and Ctrl+U scroll
/// it unless the view marks a `div` for them. Wrapped, the lines take the
/// room they need, which a list of equal rows cannot, so the whole text is
/// one `text` in a `div` as tall as its lines. It scrolls with what holds
/// it, such as a `scroll_area`, whose scrolling the field's Ctrl+D and
/// Ctrl+U reach.
pub fn code<A>(code: Code) -> Primitive<A> {
    let Code { key, text, wrap } = code;
    if wrap {
        let mut area = flex(Axis::Vertical, 0.0, vec![Primitive::from(mono(text))]);
        area.key = Some(key);
        area.layout.align = Align::Stretch;
        area.layout.padding = padding(CODE_INSET, CODE_INSET, 0.0, 0.0);
        area.sizing.shrink = 0.0;
        return Primitive::from(area);
    }

    let rows = text.split('\n').map(code_line).collect();
    Primitive::from(VirtualListProps {
        key,
        label: Line::default(),
        row_height: CODE_LINE_HEIGHT,
        section_height: None,
        total: None,
        offset: 0,
        rows,
        sections: Vec::new(),
        placeholder: code_line(""),
        scroll_x: true,
        reading: true,
        active: false,
    })
}

/// One line of code in its row, inset from the area's sides, whole: the
/// list scrolls sideways to a long one.
fn code_line<A>(line: &str) -> Primitive<A> {
    let mut row = flex(
        Axis::Horizontal,
        0.0,
        vec![unwrapped(mono(Block::sanitized(line)))],
    );
    row.layout.padding = padding(CODE_INSET, CODE_INSET, 0.0, 0.0);
    row.sizing.size.height = Size::Points(CODE_LINE_HEIGHT);
    Primitive::from(row)
}

fn mono(text: Block) -> TextProps {
    TextProps {
        text,
        size: TextSize::Sm,
        family: Family::Mono,
        ..TextProps::default()
    }
}

fn unwrapped<A>(props: TextProps) -> Primitive<A> {
    Primitive::from(TextProps {
        wrap: false,
        ..props
    })
}
