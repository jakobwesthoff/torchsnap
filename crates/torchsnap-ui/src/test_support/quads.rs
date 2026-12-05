// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The quads of the last frame as the components asked GPUI to paint them.
//!
//! Since Zed's `be07e43ea0` (gpui: Reduce overdraw using the depth buffer,
//! #66811) `Window::paint_quad` hands the scene several quads for one call
//! whenever the quad has a border or rounded corners. A fill with rounded
//! corners becomes a square interior, masked to the part inside the
//! corners, followed by up to four strips that each carry the whole quad
//! (its bounds, radii, borders and colours) under a mask that covers one
//! side. `Window::painted_quads` reports those pieces, so the same quad
//! shows up several times, the first copy with square corners. All pieces
//! are drawn; a test that asks for "the quad" has to join them first.
//!
//! A border without rounded corners goes further: its strips are plain
//! rectangles in the border's colour with no border widths left, which
//! `paints_border` recognises.

use gpui::{Edges, Quad, Window};

/// Whether `quad` paints a border, or a part of one. A border without
/// rounded corners reaches the scene as plain rectangles in the border's
/// colour with no widths left, so this also takes a fill in the colour of
/// its own border.
pub fn paints_border(quad: &Quad) -> bool {
    let has_widths = quad.border_widths != Edges::default();
    let is_border_rectangle =
        quad.border_color.a > 0.0 && quad.background.as_solid() == Some(quad.border_color);
    has_widths || is_border_rectangle
}

/// The quads of the last frame with the pieces of each `paint_quad` call
/// joined into one quad again, in paint order.
pub fn painted_quads(window: &Window) -> Vec<Quad> {
    join_pieces(window.painted_quads())
}

/// Two quads that differ at most in the mask they are clipped to.
fn same_but_mask(a: &Quad, b: &Quad) -> bool {
    a.order == b.order
        && a.bounds == b.bounds
        && a.background == b.background
        && a.border_color == b.border_color
        && a.corner_radii == b.corner_radii
        && a.border_widths == b.border_widths
        && a.border_style == b.border_style
}

/// The square interior GPUI splits off a rounded or bordered quad that has
/// a fill: the `next` quad's bounds and background, without its corners and
/// borders.
fn is_interior_of(quad: &Quad, next: &Quad) -> bool {
    quad.bounds == next.bounds
        && quad.background == next.background
        && quad.corner_radii == Default::default()
        && quad.border_widths == Edges::default()
        && (next.corner_radii != Default::default() || next.border_widths != Edges::default())
}

/// `quads` with strips that differ only in their mask joined into one
/// quad, masked to the union of theirs, and with the square interior in
/// front of its strips dropped.
pub fn join_pieces(quads: Vec<Quad>) -> Vec<Quad> {
    let mut strips_joined: Vec<Quad> = Vec::with_capacity(quads.len());
    for quad in quads {
        match strips_joined.last_mut() {
            Some(last) if same_but_mask(last, &quad) => {
                last.content_mask.bounds =
                    last.content_mask.bounds.union(&quad.content_mask.bounds);
            }
            _ => strips_joined.push(quad),
        }
    }
    let mut joined = Vec::with_capacity(strips_joined.len());
    for (index, quad) in strips_joined.iter().enumerate() {
        let is_interior = strips_joined
            .get(index + 1)
            .is_some_and(|next| is_interior_of(quad, next));
        if !is_interior {
            joined.push(*quad);
        }
    }
    joined
}

#[cfg(test)]
#[path = "quads_tests.rs"]
mod tests;
