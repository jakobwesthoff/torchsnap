// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the launcher window goes, in AppKit's global coordinates (points,
//! origin at the bottom left of the primary screen, y growing upwards).
//!
//! The rule is the 0.16 launcher's (`src-tauri/src/monitor_placement.rs` at
//! `7181e771`, ADR 0011):
//! the window centred horizontally on the work area of the screen under
//! the cursor (which the macOS overlay's `work_area` picks), the card's top
//! edge a quarter of the work area's height below the work area's top, but
//! never above it. The card also stays [`BOTTOM_MARGIN`] clear of the work
//! area's bottom: the list shows fewer rows and scrolls the rest.

use torchsnap_platform::Rect;

/// Space kept free between the card's bottom edge and the work area's
/// bottom edge, so the card never touches the dock or the screen edge.
pub const BOTTOM_MARGIN: f64 = 16.0;

/// How far the card's top edge lies below the work area's top: a quarter
/// of its height, but never less than the mascot `headroom`, which keeps
/// the window's top edge inside the work area.
pub fn card_top_below_work_top(work_height: f64, headroom: f64) -> f64 {
    (work_height * 0.25).max(headroom)
}

/// The tallest card that fits between its top edge and the bottom margin.
pub fn max_card_height(work_height: f64, headroom: f64) -> f64 {
    (work_height - card_top_below_work_top(work_height, headroom) - BOTTOM_MARGIN).max(0.0)
}

/// The window frame for a window of `width` x `height` whose card, of
/// `card_height`, starts `card_top_offset` points below the window's top
/// edge.
///
/// The card ends [`BOTTOM_MARGIN`] above the work area's bottom at the
/// latest. When even the smallest card does not fit under the quarter
/// rule, the window moves up and its headroom reaches above the work
/// area, but the card's top never does.
pub fn launcher_frame(
    work_area: Rect,
    width: f64,
    height: f64,
    card_top_offset: f64,
    card_height: f64,
) -> Rect {
    let window_below_top =
        card_top_below_work_top(work_area.height, card_top_offset) - card_top_offset;
    let lowest_start = work_area.height - BOTTOM_MARGIN - card_top_offset - card_height;
    let window_below_top = window_below_top.min(lowest_start).max(-card_top_offset);
    let window_top = work_area.top() - window_below_top;
    Rect::new(
        work_area.x + (work_area.width - width) / 2.0,
        window_top - height,
        width,
        height,
    )
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
