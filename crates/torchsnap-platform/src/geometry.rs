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
#[path = "geometry_tests.rs"]
mod tests;
