// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Bounds, ContentMask, Corners, Edges, Hsla, Quad, ScaledPixels, TestAppContext,
    VisualTestContext, div, point, prelude::*, px, red, size,
};

use super::*;

fn scaled(value: f32) -> ScaledPixels {
    ScaledPixels(value)
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds::new(
        point(scaled(x), scaled(y)),
        size(scaled(width), scaled(height)),
    )
}

/// A rounded quad of `bounds` the way GPUI hands one piece of it to the
/// scene: the whole quad, masked to `mask`.
fn piece(bounds: Bounds<ScaledPixels>, mask: Bounds<ScaledPixels>) -> Quad {
    Quad {
        bounds,
        content_mask: ContentMask { bounds: mask },
        background: Hsla::from(red()).into(),
        corner_radii: Corners::all(scaled(8.0)),
        ..Quad::default()
    }
}

/// The square interior GPUI splits off a rounded quad that has a fill.
fn interior(bounds: Bounds<ScaledPixels>, mask: Bounds<ScaledPixels>) -> Quad {
    Quad {
        corner_radii: Corners::default(),
        ..piece(bounds, mask)
    }
}

#[test]
fn the_strips_of_one_quad_join_into_one_with_the_union_of_their_masks() {
    let whole = area(0.0, 0.0, 100.0, 40.0);
    let strips = [
        piece(whole, area(0.0, 0.0, 100.0, 8.0)),
        piece(whole, area(0.0, 32.0, 100.0, 8.0)),
        piece(whole, area(0.0, 8.0, 8.0, 24.0)),
        piece(whole, area(92.0, 8.0, 8.0, 24.0)),
    ];
    let joined = join_pieces(strips.to_vec());
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].bounds, whole);
    assert_eq!(joined[0].corner_radii, Corners::all(scaled(8.0)));
    assert_eq!(joined[0].content_mask.bounds, whole);
}

#[test]
fn the_square_interior_in_front_of_its_strips_is_dropped() {
    let whole = area(0.0, 0.0, 100.0, 40.0);
    let pieces = vec![
        interior(whole, area(8.0, 8.0, 84.0, 24.0)),
        piece(whole, area(0.0, 0.0, 100.0, 8.0)),
        piece(whole, area(0.0, 32.0, 100.0, 8.0)),
    ];
    let joined = join_pieces(pieces);
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].corner_radii, Corners::all(scaled(8.0)));
}

#[test]
fn a_square_quad_without_strips_stays_alone() {
    let rectangle = interior(area(0.0, 0.0, 100.0, 40.0), area(0.0, 0.0, 100.0, 40.0));
    let joined = join_pieces(vec![rectangle]);
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].corner_radii, Corners::default());
}

#[test]
fn quads_that_differ_in_more_than_the_mask_stay_apart() {
    let whole = area(0.0, 0.0, 100.0, 40.0);
    let other_colour = Quad {
        background: Hsla::from(gpui::blue()).into(),
        ..piece(whole, whole)
    };
    let other_bounds = piece(area(0.0, 0.0, 100.0, 41.0), whole);
    let joined = join_pieces(vec![piece(whole, whole), other_colour, other_bounds]);
    assert_eq!(joined.len(), 3);
}

#[test]
fn a_square_fill_with_another_background_than_the_next_quad_is_not_an_interior() {
    let whole = area(0.0, 0.0, 100.0, 40.0);
    let fill = Quad {
        background: Hsla::from(gpui::blue()).into(),
        ..interior(whole, whole)
    };
    let joined = join_pieces(vec![fill, piece(whole, whole)]);
    assert_eq!(joined.len(), 2);
}

#[test]
fn a_border_keeps_its_widths_when_its_strips_join() {
    let whole = area(0.0, 0.0, 100.0, 40.0);
    let border = Quad {
        border_widths: Edges::all(scaled(2.0)),
        border_color: Hsla::from(red()),
        background: Hsla::transparent_black().into(),
        ..piece(whole, whole)
    };
    let joined = join_pieces(vec![border, border]);
    assert_eq!(joined.len(), 1);
    assert_eq!(joined[0].border_widths, Edges::all(scaled(2.0)));
}

fn draw_box(cx: &mut TestAppContext) -> &mut VisualTestContext {
    let (_, cx) = cx.add_window_view(|_, _| BoxView);
    cx.run_until_parked();
    cx
}

#[test]
fn a_border_with_widths_paints_a_border() {
    let border = Quad {
        border_widths: Edges::all(scaled(2.0)),
        border_color: Hsla::from(red()),
        background: Hsla::transparent_black().into(),
        ..Quad::default()
    };
    assert!(paints_border(&border));
}

#[test]
fn the_rectangles_of_a_square_border_paint_a_border() {
    let strip = Quad {
        border_color: Hsla::from(red()),
        background: Hsla::from(red()).into(),
        ..Quad::default()
    };
    assert!(paints_border(&strip));
}

#[test]
fn a_fill_without_a_border_paints_none() {
    let fill = Quad {
        border_color: Hsla::transparent_black(),
        background: Hsla::from(red()).into(),
        ..Quad::default()
    };
    assert!(!paints_border(&fill));
    let other_colour = Quad {
        border_color: Hsla::from(gpui::blue()),
        ..fill
    };
    assert!(!paints_border(&other_colour));
}

/// A rounded, filled box with a border, as the components paint them. GPUI
/// hands the scene several pieces of it, which is why `painted_quads`
/// joins them; this test fails if GPUI stops splitting.
struct BoxView;

impl Render for BoxView {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .w(px(100.0))
            .h(px(40.0))
            .rounded(px(8.0))
            .border_2()
            .border_color(red())
            .bg(gpui::blue())
    }
}

#[gpui::test]
fn the_pieces_of_a_drawn_box_join_into_its_fill_and_its_border(cx: &mut TestAppContext) {
    let cx = draw_box(cx);
    let raw = cx.update(|window, _| window.painted_quads());
    let joined = cx.update(|window, _| painted_quads(window));
    assert!(raw.len() > 2, "GPUI paints the box in {} pieces", raw.len());
    // `div` paints the fill and the border as two quads.
    let [fill, border] = joined[..] else {
        panic!("expected a fill and a border, found {joined:?}");
    };
    assert_eq!(fill.background.as_solid(), Some(gpui::blue()));
    assert_eq!(fill.border_widths, Edges::default());
    assert_eq!(fill.corner_radii, Corners::all(scaled(16.0)));
    assert_eq!(border.border_color, red());
    assert_eq!(border.border_widths, Edges::all(scaled(4.0)));
}
