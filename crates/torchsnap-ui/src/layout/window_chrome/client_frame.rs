// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame round a window whose frame the app draws: a transparent
//! margin that holds the shadow and the border that resizes the window,
//! and inside it the window's surface with a hairline edge and rounded
//! corners. Tiled edges have none of it, as the window meets the screen's
//! edge or its neighbour there.
//!
//! Where the system draws the frame, only the surface remains.

use gpui::{
    AnyElement, App, BoxShadow, CursorStyle, Div, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ResizeEdge, Styled, Tiling, Window, div, prelude::FluentBuilder, px,
};

use super::Chrome;
use crate::theme;

/// The width of the margin round a drawn frame in points: the room for the
/// shadow and the border a press on which resizes the window.
pub(super) const INSET: f32 = 10.0;

/// The side of the square at a corner whose press resizes the window in
/// both directions.
const CORNER_GRIP: f32 = 2.0 * INSET;

pub(super) fn client_frame(
    chrome: Chrome,
    content: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let palette = theme::palette(cx);
    let surface = div().size_full().bg(palette.surface).child(content);
    let Chrome::Client { tiling, .. } = chrome else {
        window.set_client_inset(px(0.));
        return surface;
    };
    // The compositor takes the window's visible frame to lie this far
    // inside the surface; GPUI leaves the margin out on tiled edges.
    window.set_client_inset(px(INSET));
    let radii = chrome.corner_radii();
    let frame = surface
        .debug_selector(|| "window-chrome-frame".into())
        .rounded_tl(radii.top_left)
        .rounded_tr(radii.top_right)
        .rounded_br(radii.bottom_right)
        .rounded_bl(radii.bottom_left)
        .border_color(palette.border)
        .when(!tiling.top, |frame| frame.border_t_1())
        .when(!tiling.right, |frame| frame.border_r_1())
        .when(!tiling.bottom, |frame| frame.border_b_1())
        .when(!tiling.left, |frame| frame.border_l_1())
        .when(!tiling.is_tiled(), |frame| {
            frame.shadow(vec![
                BoxShadow::new(px(0.), px(2.), palette.elevation_shadow_far).blur_radius(px(8.)),
            ])
        });
    let margin = px(INSET);
    div()
        .relative()
        .size_full()
        .when(!tiling.top, |outer| outer.pt(margin))
        .when(!tiling.right, |outer| outer.pr(margin))
        .when(!tiling.bottom, |outer| outer.pb(margin))
        .when(!tiling.left, |outer| outer.pl(margin))
        .child(frame)
        .children(resize_edges(tiling).into_iter().map(resize_grip))
}

/// The edges and corners a press on the margin resizes: every edge that is
/// not tiled, and a corner only when both of its edges are free.
pub(super) fn resize_edges(tiling: Tiling) -> Vec<ResizeEdge> {
    let free = |edge: &ResizeEdge| match edge {
        ResizeEdge::Top => !tiling.top,
        ResizeEdge::Right => !tiling.right,
        ResizeEdge::Bottom => !tiling.bottom,
        ResizeEdge::Left => !tiling.left,
        ResizeEdge::TopLeft => !tiling.top && !tiling.left,
        ResizeEdge::TopRight => !tiling.top && !tiling.right,
        ResizeEdge::BottomRight => !tiling.bottom && !tiling.right,
        ResizeEdge::BottomLeft => !tiling.bottom && !tiling.left,
    };
    [
        ResizeEdge::Top,
        ResizeEdge::TopRight,
        ResizeEdge::Right,
        ResizeEdge::BottomRight,
        ResizeEdge::Bottom,
        ResizeEdge::BottomLeft,
        ResizeEdge::Left,
        ResizeEdge::TopLeft,
    ]
    .into_iter()
    .filter(free)
    .collect()
}

/// The area of the margin that resizes the window at `edge`, with the
/// cursor that says so. An edge's area runs between the corner grips.
fn resize_grip(edge: ResizeEdge) -> AnyElement {
    let (inset, grip) = (px(INSET), px(CORNER_GRIP));
    let area = div()
        .debug_selector(move || format!("window-resize-{edge:?}"))
        .absolute();
    let area = match edge {
        ResizeEdge::Top => area.top_0().left(grip).right(grip).h(inset),
        ResizeEdge::Bottom => area.bottom_0().left(grip).right(grip).h(inset),
        ResizeEdge::Left => area.left_0().top(grip).bottom(grip).w(inset),
        ResizeEdge::Right => area.right_0().top(grip).bottom(grip).w(inset),
        ResizeEdge::TopLeft => area.top_0().left_0().size(grip),
        ResizeEdge::TopRight => area.top_0().right_0().size(grip),
        ResizeEdge::BottomRight => area.bottom_0().right_0().size(grip),
        ResizeEdge::BottomLeft => area.bottom_0().left_0().size(grip),
    };
    let cursor = match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    area.cursor(cursor)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
        .into_any_element()
}

#[cfg(test)]
#[path = "client_frame_tests.rs"]
mod tests;
