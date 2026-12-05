// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Bounds, Context, Modifiers, MouseButton, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px,
};

use super::*;
use crate::test_support::scrollbars::SystemScrollbars;

#[test]
fn a_labelled_area_is_a_scroll_view_node() {
    assert_eq!(
        accessible(&"Settings page".into()),
        Accessible::labelled(Role::ScrollView, "Settings page")
    );
}

const ROW: f32 = 20.0;
const VIEWPORT: f32 = 100.0;
const WIDTH: f32 = 200.0;

/// A 200 by 100 window holding `rows` rows of 20 px, so 20 rows give
/// 400 px of content and a 25 px thumb.
struct Host {
    handle: ScrollHandle,
    rows: usize,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(WIDTH)).h(px(VIEWPORT)).child(
            ScrollView::new("scroller")
                .track(&self.handle)
                .size_full()
                .children((0..self.rows).map(|row| {
                    div()
                        .h(px(ROW))
                        .child(format!("row {row}"))
                        .into_any_element()
                })),
        )
    }
}

/// The same window with the scroll position left to the view.
struct Untracked;

impl Render for Untracked {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(WIDTH))
            .h(px(VIEWPORT))
            .child(
                ScrollView::new("untracked")
                    .size_full()
                    .children((0..20).map(|row| {
                        div()
                            .h(px(ROW))
                            .child(format!("row {row}"))
                            .into_any_element()
                    })),
            )
    }
}

fn host(cx: &mut TestAppContext, rows: usize) -> (ScrollHandle, &mut VisualTestContext) {
    let handle = ScrollHandle::new();
    let shared = handle.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Host {
        handle: shared,
        rows,
    });
    settle(cx);
    (handle, cx)
}

/// Delivers the frame the scrollbar asked for after it saw the layout.
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| window.simulate_next_frame(cx));
    cx.run_until_parked();
}

fn thumb(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.debug_bounds("scrollbar-thumb")
}

fn wheel(cx: &mut VisualTestContext, dy: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(50.), px(50.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

/// A point `y` down the scrollbar's track, at the right window edge.
fn on_track(y: f32) -> Point<Pixels> {
    point(px(WIDTH - 4.), px(y))
}

#[gpui::test]
fn content_taller_than_the_viewport_scrolls(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    assert_eq!(f32::from(handle.max_offset().y), 300.0);
    wheel(cx, -40.0);
    assert_eq!(f32::from(handle.offset().y), -40.0);
}

#[gpui::test]
fn an_overflowing_view_shows_a_thumb_sized_to_the_viewport_share(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 20);
    let thumb = thumb(cx).expect("400 px in a 100 px viewport needs a thumb");
    assert_eq!(f32::from(thumb.size.height), 25.0);
    assert_eq!(f32::from(thumb.origin.y), 0.0);
}

#[gpui::test]
fn content_that_fits_shows_no_thumb(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 3);
    assert!(thumb(cx).is_none());
}

#[gpui::test]
fn the_thumb_follows_the_scroll_position(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 20);
    wheel(cx, -40.0);
    // Travel 75 px for a 300 px scroll range: 40 px scrolled is 10 px.
    let top = f32::from(thumb(cx).expect("overflowing").origin.y);
    assert!((top - 10.0).abs() < 0.01, "thumb top {top}");
}

#[gpui::test]
fn a_click_on_the_track_jumps_there(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    cx.simulate_click(on_track(50.), Modifiers::none());
    // The thumb centres on y 50, so its top sits at 37.5 of 75 travel.
    assert_eq!(f32::from(handle.offset().y), -150.0);
}

#[gpui::test]
fn dragging_the_thumb_scrolls_until_the_button_comes_up(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    cx.simulate_mouse_down(on_track(10.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(on_track(60.), MouseButton::Left, Modifiers::none());
    // Grabbed 10 px below the thumb's top, moved 50 px: top at 50 px.
    assert_eq!(f32::from(handle.offset().y), -200.0);
    cx.simulate_mouse_up(on_track(60.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(on_track(20.), MouseButton::Left, Modifiers::none());
    assert_eq!(f32::from(handle.offset().y), -200.0);
}

#[gpui::test]
fn a_drag_past_the_ends_stops_at_the_ends(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    cx.simulate_mouse_down(on_track(10.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(on_track(900.), MouseButton::Left, Modifiers::none());
    assert_eq!(f32::from(handle.offset().y), -300.0);
    cx.simulate_mouse_move(on_track(-900.), MouseButton::Left, Modifiers::none());
    assert_eq!(f32::from(handle.offset().y), 0.0);
}

#[gpui::test]
fn a_view_without_a_handle_keeps_its_own_position(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Untracked);
    settle(cx);
    wheel(cx, -40.0);
    let top = f32::from(thumb(cx).expect("overflowing").origin.y);
    assert!((top - 10.0).abs() < 0.01, "thumb top {top}");
    wheel(cx, -40.0);
    let top = f32::from(thumb(cx).expect("overflowing").origin.y);
    assert!((top - 20.0).abs() < 0.01, "thumb top {top}");
}

#[gpui::test]
fn a_view_with_a_maximum_height_takes_the_height_of_content_below_it(cx: &mut TestAppContext) {
    let height = crate::test_support::laid_out_height(cx, || {
        ScrollView::new("fitted")
            .w_full()
            .max_h(px(VIEWPORT))
            .child(div().h(px(40.)))
            .into_any_element()
    });
    assert_eq!(height, 40.0);
}

#[gpui::test]
fn a_view_with_a_maximum_height_stops_there_and_scrolls_the_rest(cx: &mut TestAppContext) {
    let handle = ScrollHandle::new();
    let tracked = handle.clone();
    let (bounds, cx) = crate::test_support::probe(cx, move || {
        ScrollView::new("fitted")
            .track(&tracked)
            .w_full()
            .max_h(px(VIEWPORT))
            .child(div().h(px(1000.)))
            .into_any_element()
    });
    settle(cx);
    assert_eq!(f32::from(bounds.size.height), VIEWPORT);
    assert_eq!(f32::from(handle.max_offset().y), 1000.0 - VIEWPORT);
}

#[gpui::test]
fn a_view_of_auto_height_takes_the_height_of_its_content_however_tall(cx: &mut TestAppContext) {
    for content in [40.0, 1000.0] {
        let height = crate::test_support::laid_out_height(cx, move || {
            ScrollView::new("natural")
                .w_full()
                .flex_shrink(1.0)
                .child(div().h(px(content)))
                .into_any_element()
        });
        assert_eq!(height, content);
    }
}

#[gpui::test]
fn a_view_shrinks_as_a_flex_item_to_the_room_its_parent_leaves(cx: &mut TestAppContext) {
    // A scroll container's automatic minimum is 0, so the view gives way to
    // the 100 px column instead of taking its 1000 px of content.
    let handle = ScrollHandle::new();
    let tracked = handle.clone();
    let (_, cx) = crate::test_support::probe(cx, move || {
        div()
            .flex()
            .flex_col()
            .h(px(VIEWPORT))
            .child(
                ScrollView::new("shrinks")
                    .track(&tracked)
                    .w_full()
                    .flex_shrink(1.0)
                    .child(div().h(px(1000.))),
            )
            .into_any_element()
    });
    settle(cx);
    assert_eq!(f32::from(handle.bounds().size.height), VIEWPORT);
    assert_eq!(f32::from(handle.max_offset().y), 1000.0 - VIEWPORT);
}

#[gpui::test]
fn the_content_area_lays_out_its_children_as_styled_and_scrolls_the_rest(cx: &mut TestAppContext) {
    let handle = ScrollHandle::new();
    let tracked = handle.clone();
    let (_, cx) = crate::test_support::probe(cx, move || {
        div()
            .h(px(VIEWPORT))
            .child(
                ScrollView::new("styled")
                    .track(&tracked)
                    .size_full()
                    .content_style(|content| content.flex().flex_col().gap(px(10.)))
                    .child(
                        div()
                            .debug_selector(|| "first".into())
                            .h(px(80.))
                            .flex_none(),
                    )
                    .child(
                        div()
                            .debug_selector(|| "second".into())
                            .h(px(80.))
                            .flex_none(),
                    ),
            )
            .into_any_element()
    });
    settle(cx);
    let first = cx.debug_bounds("first").expect("the first child");
    let second = cx.debug_bounds("second").expect("the second child");
    assert_eq!(f32::from(second.top() - first.bottom()), 10.0);
    assert_eq!(f32::from(handle.max_offset().y), 170.0 - VIEWPORT);
}

#[gpui::test]
fn a_child_of_the_content_area_takes_a_percentage_of_the_view(cx: &mut TestAppContext) {
    let (_, cx) = crate::test_support::probe(cx, move || {
        div()
            .h(px(VIEWPORT))
            .child(
                ScrollView::new("percent")
                    .size_full()
                    .content_style(|content| content.flex().flex_col())
                    .child(
                        div()
                            .debug_selector(|| "tall".into())
                            .h(px(1000.))
                            .max_h_full()
                            .flex_none(),
                    ),
            )
            .into_any_element()
    });
    settle(cx);
    let tall = cx.debug_bounds("tall").expect("the child");
    assert_eq!(f32::from(tall.size.height), VIEWPORT);
}

#[gpui::test]
fn the_thumb_is_centred_in_the_strip_of_the_track(cx: &mut TestAppContext) {
    let (_, cx) = host(cx, 20);
    let thumb = thumb(cx).expect("the content overflows");
    let strip_centre = WIDTH - super::super::scrollbar::TRACK_WIDTH / 2.0;
    let off = (f32::from(thumb.center().x) - strip_centre).abs();
    assert!(
        off < 0.5,
        "the thumb is {off} points off the strip's middle"
    );
}

#[gpui::test]
fn on_a_hiding_system_scrolling_leaves_the_bar_hidden(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(true);
    let (handle, cx) = host(cx, 20);
    assert!(thumb(cx).is_none(), "nothing scrolled yet");
    wheel(cx, -40.0);
    assert_eq!(f32::from(handle.offset().y), -40.0, "the view scrolled");
    assert!(thumb(cx).is_none(), "the scroll shows no bar");
}

#[gpui::test]
fn the_pointer_in_the_edge_strip_shows_the_bar(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(true);
    let (_, cx) = host(cx, 20);
    cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::none());
    assert!(thumb(cx).is_none(), "the pointer over the content");
    cx.simulate_mouse_move(on_track(50.), None, Modifiers::none());
    assert!(thumb(cx).is_some(), "the pointer in the strip");
    // Leaving starts the fade, which keeps the bar for a moment.
    cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::none());
    assert!(thumb(cx).is_some(), "the bar fades after the pointer left");
}

#[gpui::test]
fn a_system_that_shows_scrollbars_shows_the_bar(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(false);
    let (_, cx) = host(cx, 20);
    assert!(thumb(cx).is_some());
    wheel(cx, -40.0);
    assert!(thumb(cx).is_some(), "and keeps it after a scroll");
}
