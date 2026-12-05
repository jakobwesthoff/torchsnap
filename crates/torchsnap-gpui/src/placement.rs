// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Where the launcher window goes, in AppKit's global coordinates (points,
//! origin at the bottom left of the primary screen, y growing upwards).
//!
//! The rule is the Tauri launcher's (`monitor_placement.rs`, ADR 0072):
//! the screen under the cursor, the window centred horizontally on its
//! work area, the card's top edge a quarter of the work area's height below
//! the work area's top, but never above it.

/// A rectangle in AppKit's global coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn top(&self) -> f64 {
        self.y + self.height
    }

    /// Half-open on the right and top, so a point on the border between
    /// two screens belongs to exactly one of them.
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// A screen's full frame and its work area (`visibleFrame`: without menu
/// bar and Dock).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub frame: Rect,
    pub work_area: Rect,
}

/// The work area of the screen under the cursor, or of the first screen
/// (AppKit lists the primary screen first) when the cursor is on none.
pub fn work_area_under_cursor(screens: &[Screen], cursor: (f64, f64)) -> Option<Rect> {
    screens
        .iter()
        .find(|screen| screen.frame.contains(cursor.0, cursor.1))
        .or_else(|| screens.first())
        .map(|screen| screen.work_area)
}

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

    /// A 1512x982 laptop screen with a 33 pt menu bar, and an external
    /// 2560x1440 screen to its right whose bottom edges line up.
    fn screens() -> Vec<Screen> {
        vec![
            Screen {
                frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
                work_area: Rect::new(0.0, 0.0, 1512.0, 949.0),
            },
            Screen {
                frame: Rect::new(1512.0, 0.0, 2560.0, 1440.0),
                work_area: Rect::new(1512.0, 70.0, 2560.0, 1345.0),
            },
        ]
    }

    #[test]
    fn picks_the_screen_under_the_cursor() {
        let area = work_area_under_cursor(&screens(), (2000.0, 500.0));
        assert_eq!(area, Some(screens()[1].work_area));
        let area = work_area_under_cursor(&screens(), (100.0, 900.0));
        assert_eq!(area, Some(screens()[0].work_area));
    }

    #[test]
    fn the_border_between_screens_belongs_to_the_right_one() {
        let area = work_area_under_cursor(&screens(), (1512.0, 10.0));
        assert_eq!(area, Some(screens()[1].work_area));
    }

    #[test]
    fn falls_back_to_the_primary_screen() {
        let area = work_area_under_cursor(&screens(), (-50.0, -50.0));
        assert_eq!(area, Some(screens()[0].work_area));
        assert_eq!(work_area_under_cursor(&[], (0.0, 0.0)), None);
    }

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
