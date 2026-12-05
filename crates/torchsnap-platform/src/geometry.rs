// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Screen geometry in AppKit's global coordinates: points, origin at the
//! bottom left of the primary screen, y growing upwards.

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
    /// Backing scale factor: 2.0 on a Retina display.
    pub scale: f64,
    /// The CoreGraphics display id, which is what GPUI's `display_id`
    /// names.
    pub display_id: u32,
}

/// The screen whose frame holds the point, if any. Takes a slice so
/// that the answer to "which display is the cursor on" is one function
/// for the real and the fake screens.
pub fn screen_at(screens: &[Screen], x: f64, y: f64) -> Option<Screen> {
    screens
        .iter()
        .find(|screen| screen.frame.contains(x, y))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f64, y: f64, width: f64, height: f64, display_id: u32) -> Screen {
        let frame = Rect::new(x, y, width, height);
        Screen {
            frame,
            work_area: frame,
            scale: 2.0,
            display_id,
        }
    }

    #[test]
    fn the_cursor_is_on_the_screen_that_holds_it() {
        let screens = [
            screen(0.0, 0.0, 1440.0, 900.0, 1),
            screen(1440.0, 0.0, 1920.0, 1080.0, 2),
        ];
        assert_eq!(
            screen_at(&screens, 100.0, 100.0).map(|s| s.display_id),
            Some(1)
        );
        assert_eq!(
            screen_at(&screens, 2000.0, 500.0).map(|s| s.display_id),
            Some(2)
        );
    }

    #[test]
    fn a_point_on_the_border_belongs_to_the_right_hand_screen() {
        let screens = [
            screen(0.0, 0.0, 1440.0, 900.0, 1),
            screen(1440.0, 0.0, 1920.0, 1080.0, 2),
        ];
        assert_eq!(
            screen_at(&screens, 1440.0, 10.0).map(|s| s.display_id),
            Some(2)
        );
    }

    #[test]
    fn a_screen_below_the_primary_has_negative_coordinates() {
        let screens = [
            screen(0.0, 0.0, 1440.0, 900.0, 1),
            screen(0.0, -1080.0, 1920.0, 1080.0, 2),
        ];
        assert_eq!(
            screen_at(&screens, 50.0, -10.0).map(|s| s.display_id),
            Some(2)
        );
    }

    #[test]
    fn a_point_outside_every_screen_has_none() {
        let screens = [screen(0.0, 0.0, 1440.0, 900.0, 1)];
        assert_eq!(screen_at(&screens, -5.0, 5.0), None);
        assert_eq!(screen_at(&[], 5.0, 5.0), None);
    }
}
