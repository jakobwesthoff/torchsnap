// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finds the keyboard focus ring in the quads of the last frame.

use super::quads::paints_border;
use gpui::{Bounds, KeyDownEvent, Keystroke, Pixels, ScaledPixels, VisualTestContext, px};

/// Whether `colour` is the focus ring's, at any opacity.
pub fn is_ring(colour: gpui::Hsla, ring: gpui::Hsla) -> bool {
    (colour.h, colour.s, colour.l) == (ring.h, ring.s, ring.l)
}

/// The opacity the focus ring was painted at in the last frame, or `None`
/// when no ring is painted.
pub fn ring_alpha(cx: &mut VisualTestContext) -> Option<f32> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        crate::test_support::quads::painted_quads(window)
            .into_iter()
            .find(|quad| is_ring(quad.border_color, ring) && paints_border(quad))
            .map(|quad| quad.border_color.a)
    })
}

/// The border quad of the keyboard focus ring in the last frame, in
/// logical pixels: its bounds and the corner radius of its top left.
pub fn ring_quad(cx: &mut VisualTestContext) -> Option<(Bounds<Pixels>, f32)> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        let scale = window.scale_factor();
        crate::test_support::quads::painted_quads(window)
            .into_iter()
            .find(|quad| is_ring(quad.border_color, ring) && paints_border(quad))
            .map(|quad| {
                (
                    logical(quad.bounds, scale),
                    quad.corner_radii.top_left.0 / scale,
                )
            })
    })
}

/// Whether the clip of the ancestors cuts part of the focus ring off in
/// the last frame. `None` when no ring is painted. GPUI paints the ring's
/// border in several quads, each with a clip that covers its own strip,
/// so the check compares the ring with the union of the clips.
pub fn ring_is_clipped(cx: &mut VisualTestContext) -> Option<bool> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        let scale = window.scale_factor();
        let quads: Vec<_> = crate::test_support::quads::painted_quads(window)
            .into_iter()
            .filter(|quad| is_ring(quad.border_color, ring) && paints_border(quad))
            .collect();
        let first = quads.first()?;
        let bounds = logical(first.bounds, scale);
        let visible = quads
            .iter()
            .map(|quad| logical(quad.content_mask.bounds, scale))
            .reduce(|a, b| a.union(&b))?;
        Some(visible.intersect(&bounds) != bounds)
    })
}

/// Where the last quad of the focus ring sits in the paint order of the
/// last frame. GPUI splits the ring into several quads, and the last one
/// overlaps the fill of a neighbour to the right.
pub fn ring_order(cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        crate::test_support::quads::painted_quads(window)
            .iter()
            .rposition(|quad| is_ring(quad.border_color, ring) && paints_border(quad))
    })
}

/// The last quad with a fill that covers exactly the element named by
/// `selector` in the last frame, with its place in the paint order.
fn covering_fill(
    cx: &mut VisualTestContext,
    selector: &'static str,
) -> Option<(usize, gpui::Background)> {
    let wanted = cx.debug_bounds(selector)?;
    cx.update(|window, _| {
        let scale = window.scale_factor();
        let quads = crate::test_support::quads::painted_quads(window);
        let index = quads.iter().rposition(|quad| {
            let bounds = logical(quad.bounds, scale);
            !quad.background.is_transparent()
                && (f32::from(bounds.origin.x) - f32::from(wanted.origin.x)).abs() < 0.51
                && (f32::from(bounds.origin.y) - f32::from(wanted.origin.y)).abs() < 0.51
                && (f32::from(bounds.size.width) - f32::from(wanted.size.width)).abs() < 0.51
                && (f32::from(bounds.size.height) - f32::from(wanted.size.height)).abs() < 0.51
        })?;
        Some((index, quads[index].background))
    })
}

/// Where the last quad with a fill that covers exactly the element named
/// by `selector` sits in the paint order of the last frame.
pub fn fill_order(cx: &mut VisualTestContext, selector: &'static str) -> Option<usize> {
    covering_fill(cx, selector).map(|(index, _)| index)
}

/// The solid colour of the last fill that covers exactly the element
/// named by `selector` in the last frame, as painted before the GPU blends
/// it. `None` when nothing fills it or the fill is not a solid colour.
pub fn fill_colour(cx: &mut VisualTestContext, selector: &'static str) -> Option<gpui::Hsla> {
    covering_fill(cx, selector)?.1.as_solid()
}

/// A keyboard input that moves nothing and that no binding takes, so that
/// the focus ring shows for whatever has focus.
pub fn keyboard_input(cx: &mut VisualTestContext) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("f19").expect("f19 is a valid key"),
        is_held: false,
        prefer_character_input: false,
    });
}

/// `bounds` of a scene primitive in logical pixels.
pub fn logical(bounds: Bounds<ScaledPixels>, scale: f32) -> Bounds<Pixels> {
    Bounds::new(
        gpui::point(px(bounds.origin.x.0 / scale), px(bounds.origin.y.0 / scale)),
        gpui::size(
            px(bounds.size.width.0 / scale),
            px(bounds.size.height.0 / scale),
        ),
    )
}
