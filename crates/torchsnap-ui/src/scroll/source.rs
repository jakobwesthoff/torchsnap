// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ScrollSource` over `ScrollHandle` and `ListState`.

use gpui::{App, ListState, Point, ScrollHandle, UniformListScrollHandle, px};

use super::scrollbar::Metrics;

/// What the scrollbar reads from and writes to a scrolling element, on
/// the vertical axis. [`Horizontal`] reads a handle's horizontal axis.
pub trait ScrollSource {
    /// Content length, viewport length and the distance scrolled along the
    /// axis, measured at the last layout.
    fn metrics(&self) -> Metrics;

    /// Scrolls to `offset` pixels from the start. A source that lives in
    /// an entity updates it through `cx`.
    fn set_offset(&self, offset: f32, cx: &mut App);

    /// A thumb drag began. A list that measures rows lazily freezes the
    /// content height it reports so the thumb does not slide away under the
    /// pointer.
    fn drag_started(&self) {}

    fn drag_ended(&self) {}
}

// GPUI stores a scroll offset as the position of the content relative to
// the viewport, so it grows more negative the further one scrolls.
impl ScrollSource for ScrollHandle {
    fn metrics(&self) -> Metrics {
        let viewport = f32::from(self.bounds().size.height);
        Metrics {
            content: viewport + f32::from(self.max_offset().y),
            viewport,
            offset: -f32::from(self.offset().y),
        }
    }

    fn set_offset(&self, offset: f32, _: &mut App) {
        let current = ScrollHandle::offset(self);
        ScrollHandle::set_offset(self, Point::new(current.x, px(-offset)));
    }
}

/// The horizontal axis of a scroll handle, for a horizontal scrollbar.
#[derive(Clone)]
pub struct Horizontal(pub ScrollHandle);

impl ScrollSource for Horizontal {
    fn metrics(&self) -> Metrics {
        let viewport = f32::from(self.0.bounds().size.width);
        Metrics {
            content: viewport + f32::from(self.0.max_offset().x),
            viewport,
            offset: -f32::from(self.0.offset().x),
        }
    }

    fn set_offset(&self, offset: f32, _: &mut App) {
        let current = self.0.offset();
        self.0.set_offset(Point::new(px(-offset), current.y));
    }
}

impl ScrollSource for UniformListScrollHandle {
    fn metrics(&self) -> Metrics {
        ScrollSource::metrics(&self.0.borrow().base_handle)
    }

    fn set_offset(&self, offset: f32, cx: &mut App) {
        ScrollSource::set_offset(&self.0.borrow().base_handle, offset, cx);
    }
}

// The list answers the scrollbar's questions itself: its content height
// is what it measured so far (frozen during a drag), and moving the
// thumb to the end re-engages tail following.
impl ScrollSource for ListState {
    fn metrics(&self) -> Metrics {
        let viewport = f32::from(self.viewport_bounds().size.height);
        Metrics {
            content: viewport + f32::from(self.max_offset_for_scrollbar().y),
            viewport,
            offset: -f32::from(self.scroll_px_offset_for_scrollbar().y),
        }
    }

    fn set_offset(&self, offset: f32, _: &mut App) {
        self.set_offset_from_scrollbar(Point::new(px(0.0), px(-offset)));
    }

    fn drag_started(&self) {
        self.scrollbar_drag_started();
    }

    fn drag_ended(&self) {
        self.scrollbar_drag_ended();
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
