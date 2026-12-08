// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Bounds, Context, Modifiers, MouseButton, Pixels, Point, Render, ScrollDelta, ScrollEvent,
    TestAppContext, VisualTestContext, point, px,
};

use super::super::scrollbar::TRACK_INSET;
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
    scrollbars: ScrollbarVisibility,
    /// What the vertical track gives up at its top and its bottom.
    track_inset: (f32, f32),
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(WIDTH)).h(px(VIEWPORT)).child(
            ScrollView::new("scroller")
                .track(&self.handle)
                .scrollbars(self.scrollbars)
                .inset_track(self.track_inset.0, self.track_inset.1)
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
    host_with(cx, rows, ScrollbarVisibility::FollowSystem)
}

fn host_with(
    cx: &mut TestAppContext,
    rows: usize,
    scrollbars: ScrollbarVisibility,
) -> (ScrollHandle, &mut VisualTestContext) {
    host_inset(cx, rows, scrollbars, (0., 0.))
}

fn host_inset(
    cx: &mut TestAppContext,
    rows: usize,
    scrollbars: ScrollbarVisibility,
    track_inset: (f32, f32),
) -> (ScrollHandle, &mut VisualTestContext) {
    let handle = ScrollHandle::new();
    let shared = handle.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Host {
        handle: shared,
        rows,
        scrollbars,
        track_inset,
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
    // The track is 100 points, 96 of them inside the insets, so the
    // thumb is a quarter of 96.
    assert_eq!(f32::from(thumb.size.height), 24.0);
    assert_eq!(f32::from(thumb.origin.y), TRACK_INSET);
}

#[gpui::test]
fn an_inset_track_starts_and_ends_inside_the_insets(cx: &mut TestAppContext) {
    let (handle, cx) = host_inset(cx, 20, ScrollbarVisibility::Always, (30., 17.));
    let first = thumb(cx).expect("overflowing");
    assert_eq!(f32::from(first.origin.y), 30. + TRACK_INSET);
    // A quarter of the 49 points inside the track's gaps is under the
    // minimum, which the thumb keeps.
    assert_eq!(f32::from(first.size.height), 24.0);

    handle.set_offset(point(px(0.), -handle.max_offset().y));
    cx.update(|window, _| window.refresh());
    settle(cx);
    let last = thumb(cx).expect("overflowing");
    assert_eq!(
        f32::from(last.bottom()),
        VIEWPORT - 17. - TRACK_INSET,
        "the thumb ends above the bottom inset"
    );
}

#[gpui::test]
fn a_click_on_an_inset_track_jumps_by_the_track_not_the_view(cx: &mut TestAppContext) {
    let (handle, cx) = host_inset(cx, 20, ScrollbarVisibility::Always, (30., 17.));
    // The middle of the 53 points of track, below the 30 of the inset.
    cx.simulate_click(on_track(30. + 26.5), Modifiers::none());
    let offset = f32::from(handle.offset().y);
    assert!((offset + 150.).abs() < 1.0, "offset {offset}");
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
    // Travel 72 px for a 300 px scroll range: 40 px scrolled is 9.6 px
    // below the inset. The layout puts the thumb on half points.
    let top = f32::from(thumb(cx).expect("overflowing").origin.y);
    assert!((top - 11.6).abs() < 0.25, "thumb top {top}");
}

#[gpui::test]
fn a_click_on_the_track_jumps_there(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    cx.simulate_click(on_track(50.), Modifiers::none());
    // The thumb centres on y 50, so its top sits at 38, half way along
    // the 72 points of travel that start at the inset.
    assert_eq!(f32::from(handle.offset().y), -150.0);
}

#[gpui::test]
fn dragging_the_thumb_scrolls_until_the_button_comes_up(cx: &mut TestAppContext) {
    let (handle, cx) = host(cx, 20);
    cx.simulate_mouse_down(on_track(10.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(on_track(60.), MouseButton::Left, Modifiers::none());
    // Grabbed 8 px below the thumb's top, moved 50 px: top at 52 px, which
    // is 50 px into the 72 of travel.
    let offset = f32::from(handle.offset().y);
    assert!((offset + 50. / 72. * 300.).abs() < 0.01, "offset {offset}");
    cx.simulate_mouse_up(on_track(60.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(on_track(20.), MouseButton::Left, Modifiers::none());
    assert_eq!(f32::from(handle.offset().y), offset, "the drag is over");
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
    assert!((top - 11.6).abs() < 0.25, "thumb top {top}");
    wheel(cx, -40.0);
    let top = f32::from(thumb(cx).expect("overflowing").origin.y);
    assert!((top - 21.2).abs() < 0.25, "thumb top {top}");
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

// ---- the strip of an always shown bar ----

const STRIP: f32 = super::super::scrollbar::TRACK_WIDTH;

/// A 200 by 100 window holding a view that scrolls on `x` and `y` over one
/// block of `content` points, with a marker on the block's far corner.
struct Block {
    handle: ScrollHandle,
    x: OverflowMode,
    y: OverflowMode,
    content: (f32, f32),
    scrollbars: ScrollbarVisibility,
}

impl Render for Block {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = self.content;
        div().w(px(WIDTH)).h(px(VIEWPORT)).child(
            ScrollView::new("block")
                .track(&self.handle)
                .size_full()
                .overflow(self.x, self.y)
                .scrollbars(self.scrollbars)
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .flex_none()
                        .debug_selector(|| "block".into()),
                ),
        )
    }
}

/// The viewport of a [`Block`] in a window whose system hides idle
/// scrollbars or not.
fn block_viewport(
    cx: &mut TestAppContext,
    hides: bool,
    modes: (OverflowMode, OverflowMode),
    content: (f32, f32),
) -> (f32, f32) {
    block_viewport_with(cx, hides, modes, content, ScrollbarVisibility::FollowSystem)
}

/// [`block_viewport`] with the bars' visibility the view was asked for.
fn block_viewport_with(
    cx: &mut TestAppContext,
    hides: bool,
    (x, y): (OverflowMode, OverflowMode),
    content: (f32, f32),
    scrollbars: ScrollbarVisibility,
) -> (f32, f32) {
    let _system = SystemScrollbars::hiding(hides);
    let handle = ScrollHandle::new();
    let shared = handle.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Block {
        handle: shared,
        x,
        y,
        content,
        scrollbars,
    });
    settle(cx);
    let size = handle.bounds().size;
    (f32::from(size.width), f32::from(size.height))
}

#[gpui::test]
fn a_vertical_bar_that_is_always_shown_leaves_the_content_a_strip_of_its_own(
    cx: &mut TestAppContext,
) {
    let modes = (OverflowMode::Hidden, OverflowMode::Auto);
    let (width, height) = block_viewport(cx, false, modes, (WIDTH, 400.));
    assert_eq!(width, WIDTH - STRIP);
    assert_eq!(height, VIEWPORT, "the other axis keeps its room");
}

#[gpui::test]
fn a_horizontal_bar_that_is_always_shown_leaves_the_content_a_strip_of_its_own(
    cx: &mut TestAppContext,
) {
    let modes = (OverflowMode::Auto, OverflowMode::Hidden);
    let (width, height) = block_viewport(cx, false, modes, (600., VIEWPORT));
    assert_eq!(height, VIEWPORT - STRIP);
    assert_eq!(width, WIDTH, "the other axis keeps its room");
}

#[gpui::test]
fn on_a_hiding_system_the_content_fills_the_view_on_both_axes(cx: &mut TestAppContext) {
    let both = (OverflowMode::Auto, OverflowMode::Auto);
    let size = block_viewport(cx, true, both, (600., 400.));
    assert_eq!(size, (WIDTH, VIEWPORT));
}

#[gpui::test]
fn an_axis_that_does_not_scroll_reserves_nothing(cx: &mut TestAppContext) {
    let both = (OverflowMode::Auto, OverflowMode::Auto);
    let size = block_viewport(cx, false, both, (WIDTH, VIEWPORT));
    assert_eq!(size, (WIDTH, VIEWPORT), "content that fits");
    let size = block_viewport(cx, false, both, (WIDTH, 400.));
    assert_eq!(
        size,
        (WIDTH - STRIP, VIEWPORT),
        "only the vertical axis scrolls"
    );
    let size = block_viewport(cx, false, both, (600., VIEWPORT));
    assert_eq!(
        size,
        (WIDTH, VIEWPORT - STRIP),
        "only the horizontal axis scrolls"
    );
}

#[gpui::test]
fn content_that_does_not_scroll_keeps_the_room_of_a_shown_bar_without_a_strip(
    cx: &mut TestAppContext,
) {
    // `visible` and `hidden` draw no bar.
    let modes = (OverflowMode::Visible, OverflowMode::Hidden);
    let size = block_viewport(cx, false, modes, (600., 400.));
    assert_eq!(size, (WIDTH, VIEWPORT));
}

#[gpui::test]
fn a_bar_of_overflow_scroll_takes_its_strip_on_a_hiding_system_too(cx: &mut TestAppContext) {
    let modes = (OverflowMode::Scroll, OverflowMode::Hidden);
    let size = block_viewport(cx, true, modes, (600., VIEWPORT));
    assert_eq!(size, (WIDTH, VIEWPORT - STRIP), "the content scrolls");
    let size = block_viewport(cx, true, modes, (100., VIEWPORT));
    assert_eq!(size, (WIDTH, VIEWPORT), "the content fits");
    let modes = (OverflowMode::Hidden, OverflowMode::Scroll);
    let size = block_viewport(cx, true, modes, (WIDTH, 400.));
    assert_eq!(size, (WIDTH - STRIP, VIEWPORT), "the content scrolls");
    let size = block_viewport(cx, true, modes, (WIDTH, 40.));
    assert_eq!(size, (WIDTH, VIEWPORT), "the content fits");
}

#[gpui::test]
fn with_both_axes_reserved_the_last_content_is_clear_of_both_bars(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(false);
    let handle = ScrollHandle::new();
    let shared = handle.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Block {
        handle: shared,
        x: OverflowMode::Auto,
        y: OverflowMode::Auto,
        content: (600., 400.),
        scrollbars: ScrollbarVisibility::FollowSystem,
    });
    settle(cx);
    handle.set_offset(point(-handle.max_offset().x, -handle.max_offset().y));
    cx.update(|window, _| window.refresh());
    settle(cx);
    let block = cx.debug_bounds("block").expect("the block");
    assert_eq!(f32::from(block.right()), WIDTH - STRIP);
    assert_eq!(f32::from(block.bottom()), VIEWPORT - STRIP);
}

#[gpui::test]
fn the_corner_where_two_bars_meet_belongs_to_neither(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(false);
    let handle = ScrollHandle::new();
    let shared = handle.clone();
    let (_, cx) = cx.add_window_view(move |_, _| Block {
        handle: shared,
        x: OverflowMode::Auto,
        y: OverflowMode::Auto,
        content: (600., 400.),
        scrollbars: ScrollbarVisibility::FollowSystem,
    });
    settle(cx);
    let corner = point(px(WIDTH - STRIP / 2.), px(VIEWPORT - STRIP / 2.));
    cx.simulate_click(corner, Modifiers::none());
    assert_eq!(handle.offset(), point(px(0.), px(0.)));
}

#[test]
fn a_maximum_gives_up_the_strip_only_when_it_is_a_plain_length() {
    let plain = Length::Definite(px(100.).into());
    let strip = Length::Definite(px(100. - STRIP).into());
    assert_eq!(less_strip(plain, true), strip);
    assert_eq!(less_strip(plain, false), plain);
    let shorter_than_the_strip = Length::Definite(px(5.).into());
    assert_eq!(
        less_strip(shorter_than_the_strip, true),
        Length::Definite(px(0.).into())
    );
    let share = Length::Definite(gpui::relative(0.5));
    assert_eq!(less_strip(share, true), share);
    assert_eq!(less_strip(Length::Auto, true), Length::Auto);
}

#[gpui::test]
fn a_view_with_a_maximum_height_keeps_the_strip_of_its_bar_inside_the_maximum(
    cx: &mut TestAppContext,
) {
    let _system = SystemScrollbars::hiding(false);
    let handle = ScrollHandle::new();
    let tracked = handle.clone();
    let (_, cx) = crate::test_support::probe(cx, move || {
        ScrollView::new("fitted")
            .track(&tracked)
            .w(px(WIDTH))
            .max_h(px(VIEWPORT))
            .overflow(OverflowMode::Auto, OverflowMode::Hidden)
            .child(div().w(px(600.)).h(px(40.)))
            .into_any_element()
    });
    settle(cx);
    settle(cx);
    assert_eq!(f32::from(handle.bounds().size.height), 40.0);
    let probe = cx.debug_bounds("probe").expect("the probe");
    assert_eq!(f32::from(probe.size.height), 40.0 + STRIP);
}

#[gpui::test]
fn a_view_with_a_maximum_width_keeps_the_strip_of_its_bar_inside_the_maximum(
    cx: &mut TestAppContext,
) {
    let _system = SystemScrollbars::hiding(false);
    let handle = ScrollHandle::new();
    let tracked = handle.clone();
    // A flex row lets the view take the width its content asks for, up to
    // its maximum, and the wrapper measures what the view takes.
    let (_, cx) = crate::test_support::probe(cx, move || {
        div()
            .flex()
            .child(
                div().flex_none().debug_selector(|| "wrapper".into()).child(
                    ScrollView::new("fitted")
                        .track(&tracked)
                        .h(px(VIEWPORT))
                        .max_w(px(100.))
                        .overflow(OverflowMode::Hidden, OverflowMode::Auto)
                        .child(div().w(px(300.)).h(px(400.)).flex_none()),
                ),
            )
            .into_any_element()
    });
    settle(cx);
    settle(cx);
    assert_eq!(f32::from(handle.bounds().size.width), 100. - STRIP);
    let wrapper = cx.debug_bounds("wrapper").expect("the wrapper");
    assert_eq!(f32::from(wrapper.size.width), 100.);
}

// ---- when the bar shows ----

#[gpui::test]
fn a_bar_on_hover_stays_hidden_at_rest_on_a_system_that_shows_scrollbars(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(false);
    let (_, cx) = host_with(cx, 20, ScrollbarVisibility::OnHover);
    assert!(thumb(cx).is_none());
}

#[gpui::test]
fn a_bar_on_hover_takes_no_strip_on_a_system_that_shows_scrollbars(cx: &mut TestAppContext) {
    let both = (OverflowMode::Auto, OverflowMode::Auto);
    let size = block_viewport_with(cx, false, both, (600., 400.), ScrollbarVisibility::OnHover);
    assert_eq!(size, (WIDTH, VIEWPORT));
}

#[gpui::test]
fn the_pointer_in_the_edge_strip_shows_a_bar_on_hover_on_a_system_that_shows_scrollbars(
    cx: &mut TestAppContext,
) {
    let _system = SystemScrollbars::hiding(false);
    let (_, cx) = host_with(cx, 20, ScrollbarVisibility::OnHover);
    wheel(cx, -40.0);
    assert!(thumb(cx).is_none(), "scrolling alone shows no bar");
    cx.simulate_mouse_move(on_track(50.), None, Modifiers::none());
    assert!(thumb(cx).is_some(), "the pointer in the strip");
    // Leaving starts the fade, which keeps the bar for a moment.
    cx.simulate_mouse_move(point(px(50.), px(50.)), None, Modifiers::none());
    assert!(thumb(cx).is_some(), "the bar fades after the pointer left");
}

#[gpui::test]
fn an_always_shown_bar_takes_its_strip_on_a_system_that_hides_scrollbars(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(true);
    let (_, cx) = host_with(cx, 20, ScrollbarVisibility::Always);
    assert!(thumb(cx).is_some());
    let both = (OverflowMode::Auto, OverflowMode::Auto);
    let size = block_viewport_with(cx, true, both, (WIDTH, 400.), ScrollbarVisibility::Always);
    assert_eq!(size, (WIDTH - STRIP, VIEWPORT));
}

#[gpui::test]
fn a_bar_that_is_never_shown_draws_nothing_and_takes_no_strip(cx: &mut TestAppContext) {
    for hides in [false, true] {
        let _system = SystemScrollbars::hiding(hides);
        let (_, cx) = host_with(cx, 20, ScrollbarVisibility::Never);
        assert!(thumb(cx).is_none(), "system hiding {hides}");
        let both = (OverflowMode::Auto, OverflowMode::Auto);
        let size = block_viewport_with(cx, hides, both, (600., 400.), ScrollbarVisibility::Never);
        assert_eq!(size, (WIDTH, VIEWPORT), "system hiding {hides}");
        // Overflow `scroll` asks for a bar, which the view's own choice of
        // none outranks.
        let scroll = (OverflowMode::Scroll, OverflowMode::Scroll);
        let size = block_viewport_with(cx, hides, scroll, (600., 400.), ScrollbarVisibility::Never);
        assert_eq!(
            size,
            (WIDTH, VIEWPORT),
            "system hiding {hides}, overflow scroll"
        );
    }
}

#[gpui::test]
fn a_bar_that_is_never_shown_has_no_hover_reaction_and_no_hit_area(cx: &mut TestAppContext) {
    let _system = SystemScrollbars::hiding(true);
    let (handle, cx) = host_with(cx, 20, ScrollbarVisibility::Never);
    cx.simulate_mouse_move(on_track(50.), None, Modifiers::none());
    assert!(thumb(cx).is_none(), "the pointer in the edge strip");
    cx.simulate_click(on_track(50.), Modifiers::none());
    assert_eq!(f32::from(handle.offset().y), 0.0, "a click scrolls nothing");
}

#[gpui::test]
fn a_view_without_a_bar_still_scrolls_by_the_wheel(cx: &mut TestAppContext) {
    let (handle, cx) = host_with(cx, 20, ScrollbarVisibility::Never);
    wheel(cx, -40.0);
    assert_eq!(f32::from(handle.offset().y), -40.0);
}

#[test]
fn an_axis_of_overflow_scroll_shows_its_bar_always_unless_the_view_asked_for_none() {
    use ScrollbarVisibility::*;
    let cases = [
        (FollowSystem, OverflowMode::Scroll, Always),
        (OnHover, OverflowMode::Scroll, Always),
        (Always, OverflowMode::Scroll, Always),
        (Never, OverflowMode::Scroll, Never),
        (FollowSystem, OverflowMode::Auto, FollowSystem),
        (OnHover, OverflowMode::Auto, OnHover),
        (Never, OverflowMode::Auto, Never),
    ];
    for (requested, mode, expected) in cases {
        assert_eq!(
            visibility_on(requested, mode),
            expected,
            "{requested:?}, overflow {mode:?}"
        );
    }
}

#[gpui::test]
fn a_view_of_overflow_scroll_on_hover_keeps_its_bar_and_strip(cx: &mut TestAppContext) {
    let modes = (OverflowMode::Scroll, OverflowMode::Hidden);
    let size = block_viewport_with(
        cx,
        false,
        modes,
        (600., VIEWPORT),
        ScrollbarVisibility::OnHover,
    );
    assert_eq!(size, (WIDTH, VIEWPORT - STRIP));
}
