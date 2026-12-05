// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the launcher window goes, in AppKit's global coordinates (points,
//! origin at the bottom left of the primary screen, y growing upwards).
//!
//! The rule is the Tauri launcher's (`monitor_placement.rs`, ADR 0072):
//! the window centred horizontally on the work area of the screen under
//! the cursor (which `shell::present::panel_screen` picks), the card's top edge a quarter of the work area's height below
//! the work area's top, but never above it.

use torchsnap_platform::Rect;

/// The window frame for a window of `width` x `height` whose card starts
/// `card_top_offset` points below the window's top edge.
pub fn launcher_frame(work_area: Rect, width: f64, height: f64, card_top_offset: f64) -> Rect {
    let card_below_top = (work_area.height * 0.25 - card_top_offset).max(0.0);
    let window_top = work_area.top() - card_below_top;
    Rect::new(
        work_area.x + (work_area.width - width) / 2.0,
        window_top - height,
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centres_horizontally_and_puts_the_card_at_a_quarter() {
        let area = Rect::new(1512.0, 70.0, 2560.0, 1345.0);
        let frame = launcher_frame(area, 808.0, 400.0, 181.9);
        assert_eq!(frame.x, 1512.0 + (2560.0 - 808.0) / 2.0);
        // Card top = work top - 0.25 * 1345; the window starts 181.9 above.
        let card_top = area.top() - 0.25 * 1345.0;
        assert!((frame.top() - (card_top + 181.9)).abs() < 1e-9);
        assert_eq!(frame.height, 400.0);
    }

    #[test]
    fn the_window_never_starts_above_the_work_area() {
        // 0.25 * 600 = 150 is less than the 181.9 headroom.
        let area = Rect::new(0.0, 0.0, 1000.0, 600.0);
        let frame = launcher_frame(area, 808.0, 300.0, 181.9);
        assert_eq!(frame.top(), area.top());
    }
}
