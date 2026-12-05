// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where a link of a shaped paragraph sits on screen.
//!
//! A link is a focusable node of no size inside the paragraph's block, so
//! its layout bounds say nothing about the text. These functions measure
//! the link's text in the paragraph's [`TextLayout`] instead: the view
//! hands the box to assistive technology and scrolls to the link's line.
//!
//! A link that wraps over several lines is measured on its first line. A
//! box around all lines would also cover the paragraph text between the
//! link's two ends.

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, TextLayout, point, size};

/// The box of the link's first line. `start` and `end` are the positions
/// of the link's first and last byte index; `text_right` is the right edge
/// of the paragraph. A link that ends on a lower line than it starts runs
/// to the end of its first line, which is at most the paragraph's edge.
fn first_line_box(
    start: Point<Pixels>,
    end: Point<Pixels>,
    line_height: Pixels,
    text_right: Pixels,
) -> Bounds<Pixels> {
    let right = if end.y > start.y { text_right } else { end.x };
    Bounds::new(start, size(right - start.x, line_height))
}

/// Where the link starts. GPUI resolves the index of a wrap boundary to
/// the end of the line above, but a link whose first glyph begins a
/// wrapped line starts at that line's left edge. The index behind the
/// first glyph tells the two apart: it lies on a lower line only then.
fn start_point(
    at_start: Point<Pixels>,
    after_first_char: Point<Pixels>,
    text_left: Pixels,
) -> Point<Pixels> {
    if after_first_char.y > at_start.y {
        point(text_left, after_first_char.y)
    } else {
        at_start
    }
}

/// The box of the first line of `range` in `text`, in window pixels
/// before scaling. `None` while `layout` holds no position for the range.
pub(crate) fn link_box(
    layout: &TextLayout,
    text: &str,
    range: &Range<usize>,
) -> Option<Bounds<Pixels>> {
    let first_char = text.get(range.start..)?.chars().next()?;
    let bounds = layout.bounds();
    let start = start_point(
        layout.position_for_index(range.start)?,
        layout.position_for_index(range.start + first_char.len_utf8())?,
        bounds.left(),
    );
    let end = layout.position_for_index(range.end)?;
    Some(first_line_box(
        start,
        end,
        layout.line_height(),
        bounds.right(),
    ))
}

/// `bounds` in the physical pixels AccessKit node bounds are given in.
fn physical(bounds: Bounds<Pixels>, scale: f32) -> gpui::accesskit::Rect {
    gpui::accesskit::Rect {
        x0: f64::from(bounds.left() * scale),
        y0: f64::from(bounds.top() * scale),
        x1: f64::from(bounds.right() * scale),
        y1: f64::from(bounds.bottom() * scale),
    }
}

/// Gives `node` the bounds of the link's first line. A range the layout
/// has no position for leaves the node as it is.
pub(crate) fn write_link_bounds(
    node: &mut gpui::accesskit::Node,
    layout: &TextLayout,
    text: &str,
    range: &Range<usize>,
    scale: f32,
) {
    if let Some(bounds) = link_box(layout, text, range) {
        node.set_bounds(physical(bounds, scale));
    }
}

/// The scroll offset that shows `link`. A line fully inside `viewport`
/// leaves the offset alone, so focusing a link that is in view does not
/// move the text under the pointer. Any other line goes to the top of the
/// viewport. Both boxes are in window coordinates under the same offset,
/// so their difference is the shift still needed.
pub(crate) fn scrolled_to(
    offset: Point<Pixels>,
    viewport: Bounds<Pixels>,
    link: Bounds<Pixels>,
) -> Point<Pixels> {
    let in_view = link.top() >= viewport.top() && link.bottom() <= viewport.bottom();
    if in_view {
        return offset;
    }
    point(offset.x, offset.y + (viewport.top() - link.top()))
}

#[cfg(test)]
#[path = "link_box_tests.rs"]
mod tests;
