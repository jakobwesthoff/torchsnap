// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
