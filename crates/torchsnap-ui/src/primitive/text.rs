// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A `text`: its size, weight, family and colour in the state of the
//! actionable above, under the pointer and pressed, a line limit and
//! highlights.

use std::rc::Rc;

use gpui::{AnyElement, App, ParentElement, SharedString, Styled, StyledText, Window, div};
use torchsnap_ui_kit::primitives::TextProps;
use torchsnap_ui_kit::tokens::TextAlign;

use super::{Context, TreeOwner, look, style};
use crate::theme::Theme;

pub(super) fn render<A: Clone + 'static>(
    props: &TextProps,
    context: &Context,
    _: &Rc<dyn TreeOwner<A>>,
    _: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = Theme::of(cx);
    let color = look::color_in(props.color, &props.color_in, context);
    let colour = style::colour(color, &theme);
    let element = style::text_style(
        div(),
        props.size,
        props.weight,
        props.family,
        colour,
        &theme,
    );
    let element = match props.max_lines {
        Some(lines) => element.line_clamp(usize::from(lines)).text_ellipsis(),
        None => element,
    };
    // GPUI measures a text's smallest width on one unwrapped line, so in a
    // row a wrapping text would keep its whole line and run past the edge.
    // A minimum of nothing lets it shrink and wrap in the room the row
    // leaves; a label that must stay whole goes in a `div` that does not
    // shrink. TODO: the widest word as the minimum, as CSS has it
    // (01M8M9KVN4GS69B5VWJ0K89PA4-give-a-wrapping-text-its-widest-word-as-its-minimum-width.md).
    let element = if props.wrap {
        element.min_w_0()
    } else {
        element.whitespace_nowrap()
    };
    // A text of one line has nothing to wrap. Without wrapping, GPUI cuts
    // the line only when its shaped width does not fit; with wrapping it
    // decides by the sum of the characters' advances, which leaves out the
    // kerning and so exceeds the shaped width. A one-line text laid out at
    // exactly its own width, as beside a spacer, would end in an ellipsis.
    let element = if props.max_lines == Some(1) {
        element.whitespace_nowrap()
    } else {
        element
    };
    let element = match props.align {
        // Set even for the default, so a parent that centres its text,
        // such as the welcome page's column, leaves the text at the start.
        TextAlign::Start => element.text_left(),
        TextAlign::Center => element.text_center(),
        TextAlign::End => element.text_right(),
    };
    let text = SharedString::from(props.text.clone().into_string());
    if props.highlights.is_empty() {
        return look::with_pointer_colours(element.child(text), &props.color_in, context, &theme);
    }
    // The look of a match in a list row's title.
    let highlight = gpui::HighlightStyle {
        color: Some(theme.colors.accent_text),
        font_weight: Some(gpui::FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let ranges = highlight_ranges(&text, &props.highlights);
    let element = element.child(
        StyledText::new(text).with_highlights(ranges.into_iter().map(|range| (range, highlight))),
    );
    look::with_pointer_colours(element, &props.color_in, context, &theme)
}

/// The byte ranges of `text` that the UTF-16 code unit offsets
/// `highlights` fall in, neighbouring characters in one range. The check
/// lets only strictly ascending offsets through, so one cursor walks them
/// beside the characters: the work grows with the text and the offsets,
/// not with their product.
pub(super) fn highlight_ranges(text: &str, highlights: &[u32]) -> Vec<std::ops::Range<usize>> {
    let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let mut offsets = highlights.iter().copied().peekable();
    let mut unit = 0u32;
    for (start, character) in text.char_indices() {
        let width = character.len_utf16() as u32;
        let end_unit = unit + width;
        let mut lit = false;
        // Every offset inside this character lights it; the cursor passes
        // them all, so the next character starts with its own.
        while let Some(offset) = offsets.next_if(|offset| *offset < end_unit) {
            lit |= offset >= unit;
        }
        if lit {
            let end = start + character.len_utf8();
            match ranges.last_mut() {
                Some(last) if last.end == start => last.end = end,
                _ => ranges.push(start..end),
            }
        }
        if offsets.peek().is_none() {
            break;
        }
        unit = end_unit;
    }
    ranges
}
