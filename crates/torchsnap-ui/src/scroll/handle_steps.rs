// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Scrolling a pane through its [`ScrollHandle`] from outside, for an
//! owner that keeps the keyboard focus elsewhere: it asks [`overflows`]
//! whether there is anything to scroll and moves the pane by a line
//! ([`LINE_STEP`]) or half a page ([`half_page`]) with [`scroll_by`].

use gpui::{ScrollHandle, point, px};

/// How far a line key moves the pane: one line of body text.
pub const LINE_STEP: f32 = 20.0;

/// The distance `handle` is scrolled from the top, in points.
pub fn scrolled(handle: &ScrollHandle) -> f32 {
    -f32::from(handle.offset().y)
}

/// Whether the content is taller than the pane.
pub fn overflows(handle: &ScrollHandle) -> bool {
    f32::from(handle.max_offset().y) > 0.0
}

/// Half the pane's height, the step of a scroll from outside.
pub fn half_page(handle: &ScrollHandle) -> f32 {
    f32::from(handle.bounds().size.height) / 2.0
}

/// Scrolls `handle` by `distance` points, down when positive, kept within
/// the content.
pub fn scroll_by(handle: &ScrollHandle, distance: f32) {
    let limit = f32::from(handle.max_offset().y).max(0.0);
    let target = (scrolled(handle) + distance).clamp(0.0, limit);
    handle.set_offset(point(px(0.), px(-target)));
}

#[cfg(test)]
#[path = "handle_steps_tests.rs"]
mod tests;
