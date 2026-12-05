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
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use gpui::{IntoElement, ParentElement, Styled, StyledText, TestAppContext, div, px};

    use super::*;
    use crate::test_support::probe;

    fn px_point(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(px_point(x, y), size(px(w), px(h)))
    }

    #[test]
    fn a_link_on_one_line_is_boxed_from_its_start_to_its_end() {
        let boxed = first_line_box(px_point(30., 40.), px_point(80., 40.), px(20.), px(300.));
        assert_eq!(boxed, rect(30., 40., 50., 20.));
    }

    #[test]
    fn a_wrapped_link_is_boxed_to_the_right_edge_of_the_text() {
        let boxed = first_line_box(px_point(200., 40.), px_point(50., 60.), px(20.), px(300.));
        assert_eq!(boxed, rect(200., 40., 100., 20.));
    }

    #[test]
    fn the_box_of_a_wrapped_link_is_one_line_tall() {
        let boxed = first_line_box(px_point(10., 0.), px_point(10., 80.), px(20.), px(300.));
        assert_eq!(boxed.size.height, px(20.));
    }

    #[test]
    fn a_start_behind_a_wrap_moves_to_the_left_edge_of_the_lower_line() {
        let at_start = px_point(280., 0.);
        let lower = px_point(9., 20.);
        assert_eq!(start_point(at_start, lower, px(5.)), px_point(5., 20.));
    }

    #[test]
    fn a_start_on_its_own_line_stays_where_it_is() {
        let at_start = px_point(30., 20.);
        let after = px_point(39., 20.);
        assert_eq!(start_point(at_start, after, px(5.)), at_start);
    }

    #[test]
    fn physical_bounds_are_logical_bounds_times_scale() {
        let physical_box = physical(rect(10., 20., 30., 40.), 2.);
        assert_eq!(
            (
                physical_box.x0,
                physical_box.y0,
                physical_box.x1,
                physical_box.y1
            ),
            (20., 40., 80., 120.)
        );
        let unscaled = physical(rect(10., 20., 30., 40.), 1.);
        assert_eq!((unscaled.x0, unscaled.x1), (10., 40.));
    }

    #[test]
    fn a_link_below_the_viewport_scrolls_to_the_top_of_it() {
        let viewport = rect(0., 100., 300., 100.);
        let link = rect(40., 700., 50., 20.);
        let offset = scrolled_to(px_point(0., -10.), viewport, link);
        assert_eq!(offset, px_point(0., -610.));
    }

    #[test]
    fn a_link_above_the_viewport_scrolls_to_the_top_of_it() {
        let viewport = rect(0., 100., 300., 100.);
        let link = rect(40., 20., 50., 20.);
        let offset = scrolled_to(px_point(0., -500.), viewport, link);
        assert_eq!(offset, px_point(0., -420.));
    }

    #[test]
    fn a_link_fully_in_view_does_not_scroll() {
        let viewport = rect(0., 100., 300., 100.);
        let link = rect(40., 150., 50., 20.);
        let offset = px_point(0., -30.);
        assert_eq!(scrolled_to(offset, viewport, link), offset);
    }

    #[test]
    fn a_link_cut_off_by_the_viewport_edge_scrolls() {
        let viewport = rect(0., 100., 300., 100.);
        let link = rect(40., 190., 50., 20.);
        let offset = scrolled_to(px_point(0., 0.), viewport, link);
        assert_eq!(offset, px_point(0., -90.));
    }

    /// Lays `text` out in a box `width` wide and returns the layout the
    /// text element measured.
    fn laid_out(cx: &mut TestAppContext, text: &'static str, width: f32) -> TextLayout {
        let slot: Rc<RefCell<Option<TextLayout>>> = Rc::default();
        let capture = slot.clone();
        let (_, _cx) = probe(cx, move || {
            let styled = StyledText::new(text);
            *capture.borrow_mut() = Some(styled.layout().clone());
            div().w(px(width)).child(styled).into_any_element()
        });
        slot.take().expect("the probe built the text")
    }

    #[gpui::test]
    fn a_laid_out_link_is_boxed_between_its_start_and_its_end(cx: &mut TestAppContext) {
        let text = "see link now";
        let layout = laid_out(cx, text, 400.);
        let boxed = link_box(&layout, text, &(4..8)).expect("the text was laid out");
        let (start, end) = (
            layout.position_for_index(4).expect("start is in the text"),
            layout.position_for_index(8).expect("end is in the text"),
        );
        assert_eq!(boxed.origin, start);
        assert_eq!(boxed.size.width, end.x - start.x);
        assert!(boxed.size.width > px(0.));
        assert_eq!(boxed.size.height, layout.line_height());
    }

    #[gpui::test]
    fn a_link_that_wraps_is_boxed_on_its_first_line_only(cx: &mut TestAppContext) {
        let text = "xx link words that run on and on over several lines of text";
        let layout = laid_out(cx, text, 200.);
        let range = 3..text.len();
        let first = layout.position_for_index(range.start).expect("in text");
        let last = layout.position_for_index(range.end).expect("in text");
        assert!(last.y > first.y, "the link must wrap in this width");
        let boxed = link_box(&layout, text, &range).expect("the text was laid out");
        assert_eq!(boxed.origin, first);
        assert_eq!(boxed.size.height, layout.line_height());
        assert_eq!(boxed.right(), layout.bounds().right());
    }

    #[gpui::test]
    fn a_link_that_begins_a_wrapped_line_is_boxed_on_that_line(cx: &mut TestAppContext) {
        let text = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll";
        let layout = laid_out(cx, text, 200.);
        // The index of a wrap boundary resolves to the line above, so the
        // first index that lies on the second line is one past it.
        let first_line_y = layout.position_for_index(0).expect("in text").y;
        let past = (0..text.len())
            .find(|&i| layout.position_for_index(i).expect("in text").y > first_line_y)
            .expect("the text wraps in this width");
        let boundary = past - 1;
        let second_line_y = layout.position_for_index(past).expect("in text").y;
        let boxed = link_box(&layout, text, &(boundary..text.len())).expect("laid out");
        assert_eq!(boxed.origin.y, second_line_y);
        assert_eq!(boxed.origin.x, layout.bounds().left());
    }

    #[gpui::test]
    fn a_link_node_gets_the_physical_bounds_of_its_box(cx: &mut TestAppContext) {
        let text = "see link now";
        let layout = laid_out(cx, text, 400.);
        let boxed = link_box(&layout, text, &(4..8)).expect("the text was laid out");
        let mut node = gpui::accesskit::Node::new(gpui::Role::Link);
        write_link_bounds(&mut node, &layout, text, &(4..8), 2.);
        assert_eq!(node.bounds(), Some(physical(boxed, 2.)));
    }

    #[gpui::test]
    fn a_range_outside_the_text_leaves_the_node_without_bounds(cx: &mut TestAppContext) {
        let text = "short";
        let layout = laid_out(cx, text, 400.);
        let mut node = gpui::accesskit::Node::new(gpui::Role::Link);
        write_link_bounds(&mut node, &layout, text, &(40..50), 2.);
        assert_eq!(node.bounds(), None);
    }
}
