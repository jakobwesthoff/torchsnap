// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `ScrollSource` over `ScrollHandle` and `ListState`.

use gpui::{ListState, Point, ScrollHandle, UniformListScrollHandle, px};

use super::scrollbar::Metrics;

/// What the scrollbar reads from and writes to a scrolling element. The
/// axis is vertical: nothing built on this crate scrolls sideways.
pub trait ScrollSource {
    /// Content height, viewport height and the distance scrolled, measured
    /// at the last layout.
    fn metrics(&self) -> Metrics;

    /// Scrolls to `offset` pixels from the start.
    fn set_offset(&self, offset: f32);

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

    fn set_offset(&self, offset: f32) {
        let current = ScrollHandle::offset(self);
        ScrollHandle::set_offset(self, Point::new(current.x, px(-offset)));
    }
}

impl ScrollSource for UniformListScrollHandle {
    fn metrics(&self) -> Metrics {
        ScrollSource::metrics(&self.0.borrow().base_handle)
    }

    fn set_offset(&self, offset: f32) {
        ScrollSource::set_offset(&self.0.borrow().base_handle, offset);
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

    fn set_offset(&self, offset: f32) {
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
mod tests {
    use super::*;

    #[test]
    fn a_scroll_handle_reports_the_distance_scrolled_as_positive() {
        let handle = ScrollHandle::new();
        ScrollSource::set_offset(&handle, 40.0);
        assert_eq!(handle.offset().y, px(-40.0));
        assert_eq!(handle.metrics().offset, 40.0);
    }

    #[test]
    fn a_scroll_handle_keeps_its_horizontal_offset() {
        let handle = ScrollHandle::new();
        handle.set_offset(Point::new(px(-7.0), px(0.0)));
        ScrollSource::set_offset(&handle, 12.0);
        assert_eq!(handle.offset().x, px(-7.0));
    }

    #[test]
    fn a_list_without_layout_reports_nothing_to_scroll() {
        let state = ListState::new(10, gpui::ListAlignment::Top, px(100.0));
        let metrics = state.metrics();
        assert!(!metrics.is_scrollable());
        assert_eq!(metrics.offset, 0.0);
    }

    #[test]
    fn dragging_a_list_thumb_marks_the_list_as_dragged() {
        let state = ListState::new(10, gpui::ListAlignment::Top, px(100.0));
        state.drag_started();
        assert!(state.is_scrollbar_dragging());
        state.drag_ended();
        assert!(!state.is_scrollbar_dragging());
    }
}
