// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finds the keyboard focus ring in the quads of the last frame.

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
        window
            .painted_quads()
            .into_iter()
            .find(|quad| is_ring(quad.border_color, ring) && quad.border_widths.top.0 > 0.0)
            .map(|quad| quad.border_color.a)
    })
}

/// The border quad of the keyboard focus ring in the last frame, in
/// logical pixels: its bounds and the corner radius of its top left.
pub fn ring_quad(cx: &mut VisualTestContext) -> Option<(Bounds<Pixels>, f32)> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .find(|quad| is_ring(quad.border_color, ring) && quad.border_widths.top.0 > 0.0)
            .map(|quad| {
                (
                    logical(quad.bounds, scale),
                    quad.corner_radii.top_left.0 / scale,
                )
            })
    })
}

/// Whether any ring quad of the last frame reaches beyond the clip its
/// ancestors give it, so that part of the ring is cut off. `None` when no
/// ring is painted.
pub fn ring_is_clipped(cx: &mut VisualTestContext) -> Option<bool> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        let scale = window.scale_factor();
        let mut quads = window
            .painted_quads()
            .into_iter()
            .filter(|quad| is_ring(quad.border_color, ring) && quad.border_widths.top.0 > 0.0)
            .peekable();
        quads.peek()?;
        Some(quads.any(|quad| {
            let (bounds, mask) = (
                logical(quad.bounds, scale),
                logical(quad.content_mask.bounds, scale),
            );
            mask.intersect(&bounds) != bounds
        }))
    })
}

/// A keyboard input that moves nothing, so that the focus ring shows for
/// whatever has focus.
pub fn keyboard_input(cx: &mut VisualTestContext) {
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("tab").expect("tab is a valid key"),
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
