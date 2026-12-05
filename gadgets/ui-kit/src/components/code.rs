// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Code: a block of monospaced text, drawn a line at a time so a long one
//! costs only the lines in view.

use super::long_text::{LINE_INSET, line_list};
use super::{flex, padding};
use crate::primitives::TextProps;
use crate::text::Block;
use crate::tokens::{Align, Axis, Family, TextSize};
use crate::{Key, Primitive, RowSource};

/// How tall one line of code or of a long text is.
pub const CODE_LINE_HEIGHT: f32 = 20.0;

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
        area.layout.padding = padding(LINE_INSET, LINE_INSET, 0.0, 0.0);
        area.sizing.shrink = 0.0;
        return Primitive::from(area);
    }

    let lines = text
        .split('\n')
        .map(str::to_owned)
        .collect::<RowSource<String>>();
    line_list(key, Family::Mono, lines)
}

fn mono(text: Block) -> TextProps {
    TextProps {
        text,
        size: TextSize::Sm,
        family: Family::Mono,
        ..TextProps::default()
    }
}
