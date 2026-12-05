// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::prelude::FluentBuilder;
use gpui::{
    Bounds, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Point, Render,
    StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, div, point, px, size,
};

use super::*;
use crate::controls::testing::{Count, focus_first_tab_stop, press};

const TRIGGER: (f32, f32) = (80.0, 28.0);
const CONTENT: (f32, f32) = (200.0, 120.0);

/// A window holding one popover whose trigger sits at `(x, y)`.
struct Host {
    x: f32,
    y: f32,
    open: bool,
    content: (f32, f32),
    dismissed: Count,
    left: Count,
    match_width: bool,
    area: Option<Bounds<Pixels>>,
    /// The content has no height of its own and holds a shrinkable child
    /// taller than any room.
    shrinking: bool,
}

impl Host {
    fn at(x: f32, y: f32, dismissed: &Count) -> Self {
        Self {
            x,
            y,
            open: true,
            content: CONTENT,
            dismissed: dismissed.clone(),
            left: Count::default(),
            match_width: false,
            area: None,
            shrinking: false,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let dismissed = self.dismissed.clone();
        let left = self.left.clone();
        let (width, height) = self.content;
        let shrinking = self.shrinking;
        div().size_full().child(
            div().absolute().left(px(self.x)).top(px(self.y)).child(
                Popover::new("popover")
                    .open(self.open)
                    .when(!shrinking, |popover| popover.content_height(height))
                    .when_some(self.area, |popover, area| popover.within(area))
                    .match_trigger_width(self.match_width)
                    .on_dismiss(move |_, _| dismissed.bump())
                    .on_leave(move |_, _| left.bump())
                    .trigger(
                        div()
                            .id("trigger")
                            .tab_stop(true)
                            .focusable()
                            .debug_selector(|| "popover-trigger".into())
                            .w(px(TRIGGER.0))
                            .h(px(TRIGGER.1)),
                    )
                    .child(if shrinking {
                        div()
                            .debug_selector(|| "shrinking".into())
                            .min_h_0()
                            .overflow_hidden()
                            .w(px(width))
                            .child(div().h(px(height)))
                            .into_any_element()
                    } else {
                        div()
                            .debug_selector(|| "inner".into())
                            .w(px(width))
                            .h(px(height))
                            .into_any_element()
                    }),
            ),
        )
    }
}

fn host(
    cx: &mut TestAppContext,
    build: impl FnOnce(&Count) -> Host,
) -> (&mut VisualTestContext, Count, gpui::Entity<Host>) {
    let count = Count::default();
    let host = build(&count);
    let (view, cx) = cx.add_window_view(|_, _| host);
    cx.run_until_parked();
    (cx, count, view)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is not drawn"))
}

fn window_size(cx: &mut VisualTestContext) -> (f32, f32) {
    cx.update(|window, _| {
        let size = window.viewport_size();
        (f32::from(size.width), f32::from(size.height))
    })
}

#[gpui::test]
fn a_closed_popover_draws_only_its_trigger(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host {
        open: false,
        ..Host::at(100.0, 100.0, count)
    });
    assert!(cx.debug_bounds("popover-trigger").is_some());
    assert!(cx.debug_bounds("popover-content").is_none());
}

#[gpui::test]
fn an_open_popover_sits_below_its_trigger_aligned_to_its_left_edge(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    assert_eq!(content.left(), trigger.left());
    assert_eq!(
        f32::from(content.top()),
        f32::from(trigger.bottom()) + Popover::GAP
    );
    assert_eq!(f32::from(content.size.height), CONTENT.1);
}

#[gpui::test]
fn a_trigger_near_the_bottom_opens_the_content_above_without_covering_it(cx: &mut TestAppContext) {
    let (_, height) = {
        let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        window_size(cx)
    };
    let (cx, _, _) = host(cx, |count| {
        Host::at(100.0, height - TRIGGER.1 - 10.0, count)
    });
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    assert_eq!(
        f32::from(content.bottom()),
        f32::from(trigger.top()) - Popover::GAP
    );
    assert!(content.top() >= px(0.));
}

#[gpui::test]
fn a_trigger_at_the_top_edge_opens_below(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host::at(100.0, 0.0, count));
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    assert!(content.top() >= trigger.bottom());
}

#[gpui::test]
fn a_trigger_at_the_right_edge_keeps_the_content_inside_the_window(cx: &mut TestAppContext) {
    let width = {
        let (cx, _, _) = host(cx, |count| Host::at(100.0, 100.0, count));
        window_size(cx).0
    };
    let (cx, _, _) = host(cx, |count| Host::at(width - TRIGGER.0, 100.0, count));
    let content = bounds(cx, "popover-content");
    assert_eq!(
        f32::from(content.right()),
        width - f32::from(crate::theme::Metrics::standard().window_margin)
    );
}

#[gpui::test]
fn a_trigger_at_the_left_edge_keeps_the_content_inside_the_window(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host::at(0.0, 100.0, count));
    let content = bounds(cx, "popover-content");
    assert!(content.left() >= px(0.));
    assert!(content.right() <= px(window_size(cx).0));
}

#[gpui::test]
fn content_taller_than_the_room_is_capped_to_the_window(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host {
        content: (200.0, 5000.0),
        ..Host::at(100.0, 100.0, count)
    });
    let (_, height) = window_size(cx);
    let content = bounds(cx, "popover-content");
    assert!(content.top() >= px(0.));
    assert!(
        f32::from(content.bottom())
            <= height - f32::from(crate::theme::Metrics::standard().window_margin)
    );
}

#[gpui::test]
fn the_content_can_be_as_wide_as_the_trigger(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host {
        content: (20.0, 40.0),
        match_width: true,
        ..Host::at(100.0, 100.0, count)
    });
    assert_eq!(
        bounds(cx, "popover-content").size.width,
        bounds(cx, "popover-trigger").size.width
    );
}

#[gpui::test]
fn a_click_outside_dismisses_once(cx: &mut TestAppContext) {
    let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
    cx.simulate_click(point(px(600.), px(500.)), Modifiers::default());
    assert_eq!(dismissed.get(), 1);
}

#[gpui::test]
fn a_click_inside_the_content_does_not_dismiss(cx: &mut TestAppContext) {
    let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
    let content = bounds(cx, "popover-content");
    cx.simulate_click(content.center(), Modifiers::default());
    assert_eq!(dismissed.get(), 0);
}

#[gpui::test]
fn a_click_on_the_trigger_is_not_an_outside_click(cx: &mut TestAppContext) {
    let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
    let trigger = bounds(cx, "popover-trigger");
    cx.simulate_click(trigger.center(), Modifiers::default());
    assert_eq!(dismissed.get(), 0);
}

#[gpui::test]
fn a_click_outside_a_closed_popover_dismisses_nothing(cx: &mut TestAppContext) {
    let (cx, dismissed, _) = host(cx, |count| Host {
        open: false,
        ..Host::at(100.0, 100.0, count)
    });
    cx.simulate_click(point(px(600.), px(500.)), Modifiers::default());
    assert_eq!(dismissed.get(), 0);
}

#[gpui::test]
fn escape_dismisses_an_open_popover_and_ignores_a_closed_one(cx: &mut TestAppContext) {
    let (cx, dismissed, _) = host(cx, |count| Host::at(100.0, 100.0, count));
    focus_first_tab_stop(cx);
    press(cx, "escape");
    assert_eq!(dismissed.get(), 1);

    let (cx, dismissed, _) = host(cx, |count| Host {
        open: false,
        ..Host::at(100.0, 100.0, count)
    });
    focus_first_tab_stop(cx);
    press(cx, "escape");
    assert_eq!(dismissed.get(), 0);
}

#[gpui::test]
fn the_trigger_keeps_its_place_when_the_popover_opens(cx: &mut TestAppContext) {
    let (cx, _, view) = host(cx, |count| Host {
        open: false,
        ..Host::at(100.0, 100.0, count)
    });
    let closed = bounds(cx, "popover-trigger");
    view.update(cx, |host, cx| {
        host.open = true;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(bounds(cx, "popover-trigger"), closed);
    assert!(cx.debug_bounds("popover-content").is_some());
}

const GAP: f32 = 4.0;
const MARGIN: f32 = 8.0;

fn window() -> Bounds<Pixels> {
    Bounds::new(point(px(0.0), px(0.0)), size(px(800.0), px(600.0)))
}

fn trigger_at(left: f32, top: f32, bottom: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(top)), size(px(80.0), px(bottom - top)))
}

fn at(top: f32, bottom: f32, wanted: f32) -> Placement {
    place(
        trigger_at(100.0, top, bottom),
        window(),
        wanted,
        GAP,
        MARGIN,
    )
}

#[test]
fn content_that_fits_below_opens_below_at_its_full_height() {
    let placement = at(100.0, 128.0, 200.0);
    assert_eq!(placement.side, Side::Below);
    assert_eq!(placement.max_height, 200.0);
}

#[test]
fn content_that_does_not_fit_below_flips_above_when_there_is_room() {
    let placement = at(400.0, 428.0, 300.0);
    assert_eq!(placement.side, Side::Above);
    assert_eq!(placement.max_height, 300.0);
}

#[test]
fn content_that_fits_neither_side_takes_the_roomier_side_capped() {
    // Below: 600 - 8 - (428 + 4) = 160. Above: 400 - 4 - 8 = 388.
    let above = at(400.0, 428.0, 500.0);
    assert_eq!((above.side, above.max_height), (Side::Above, 388.0));
    // Below: 600 - 8 - (110 + 4) = 478. Above: 80 - 4 - 8 = 68.
    let below = at(80.0, 110.0, 800.0);
    assert_eq!((below.side, below.max_height), (Side::Below, 478.0));
}

#[test]
fn equal_room_prefers_below() {
    // Below: 600 - 8 - (308 + 4) = 280. Above: 292 - 4 - 8 = 280.
    assert_eq!(at(292.0, 308.0, 900.0).side, Side::Below);
}

#[test]
fn a_trigger_with_no_room_on_either_side_gets_zero_height_not_negative() {
    assert_eq!(at(0.0, 600.0, 100.0).max_height, 0.0);
}

#[test]
fn zero_wanted_height_stays_zero() {
    assert_eq!(at(100.0, 128.0, 0.0).max_height, 0.0);
}

/// A card inside the window: 100 to 500 across and 50 to 350 down.
fn card() -> Bounds<Pixels> {
    Bounds::new(point(px(100.0), px(50.0)), size(px(400.0), px(300.0)))
}

#[test]
fn the_room_of_an_area_is_the_area_not_the_window() {
    // The trigger sits at the card's bottom edge. Below it the window has
    // 600 - 8 - 340 room, the card has none. Above: 330 - 4 - (50 + 8).
    let trigger = trigger_at(400.0, 330.0, 340.0);
    let placement = place(trigger, card(), 900.0, GAP, MARGIN);
    assert_eq!(placement.side, Side::Above);
    assert_eq!(placement.max_height, 268.0);
}

#[test]
fn an_area_caps_the_height_below_at_its_own_bottom() {
    // Below: 350 - 8 - (110 + 4) = 228.
    let trigger = trigger_at(120.0, 90.0, 110.0);
    let placement = place(trigger, card(), 900.0, GAP, MARGIN);
    assert_eq!((placement.side, placement.max_height), (Side::Below, 228.0));
}

#[test]
fn a_trigger_in_the_right_half_of_the_area_aligns_the_content_to_its_right_edge() {
    let right = place(trigger_at(400.0, 300.0, 320.0), card(), 100.0, GAP, MARGIN);
    let left = place(trigger_at(120.0, 300.0, 320.0), card(), 100.0, GAP, MARGIN);
    assert!(right.right_aligned);
    assert!(!left.right_aligned);
}

#[test]
fn the_content_is_at_most_as_wide_as_the_area_less_its_margins() {
    let placement = place(trigger_at(400.0, 300.0, 320.0), card(), 100.0, GAP, MARGIN);
    assert_eq!(placement.max_width, 384.0);
}

#[test]
fn a_pointer_in_the_gap_between_trigger_and_content_is_inside_the_zone() {
    let trigger = trigger_at(100.0, 300.0, 328.0);
    let content = Bounds::new(point(px(100.0), px(332.0)), size(px(200.0), px(100.0)));
    // In the trigger, in the content, and in the gap strip between them.
    for position in [(140.0, 310.0), (150.0, 400.0), (170.0, 330.0)] {
        assert!(
            in_hover_zone(point(px(position.0), px(position.1)), trigger, content),
            "{position:?}"
        );
    }
    // Beside the gap, where the content is wider than the trigger, and
    // beyond both.
    for position in [(250.0, 330.0), (50.0, 310.0), (140.0, 450.0)] {
        assert!(
            !in_hover_zone(point(px(position.0), px(position.1)), trigger, content),
            "{position:?}"
        );
    }
}

// =========================================================
// Within an area, and leaving
// =========================================================

fn within_card(count: &Count, x: f32, y: f32) -> Host {
    Host {
        area: Some(card()),
        ..Host::at(x, y, count)
    }
}

#[gpui::test]
fn content_in_an_area_opens_above_a_trigger_at_its_bottom_edge(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| within_card(count, 120.0, 320.0));
    let area = card();
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    assert_eq!(
        f32::from(content.bottom()),
        f32::from(trigger.top()) - Popover::GAP
    );
    assert!(content.top() >= area.top(), "{content:?} leaves {area:?}");
}

#[gpui::test]
fn content_taller_than_its_area_is_capped_inside_it(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host {
        content: (200.0, 5000.0),
        ..within_card(count, 120.0, 320.0)
    });
    let area = card();
    let content = bounds(cx, "popover-content");
    assert!(content.top() >= area.top(), "{content:?} leaves {area:?}");
    assert!(
        content.bottom() <= area.bottom(),
        "{content:?} leaves {area:?}"
    );
}

#[gpui::test]
fn a_trigger_at_the_right_of_an_area_gets_content_ending_at_its_right_edge(
    cx: &mut TestAppContext,
) {
    let (cx, _, _) = host(cx, |count| within_card(count, 400.0, 320.0));
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    assert_eq!(content.right(), trigger.right());
    assert!(content.left() >= card().left());
}

#[gpui::test]
fn a_trigger_at_the_left_of_an_area_keeps_the_content_at_its_left_edge(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| within_card(count, 120.0, 320.0));
    assert_eq!(
        bounds(cx, "popover-content").left(),
        bounds(cx, "popover-trigger").left()
    );
}

#[gpui::test]
fn a_child_that_may_shrink_scrolls_in_the_height_the_room_leaves(cx: &mut TestAppContext) {
    let (cx, _, _) = host(cx, |count| Host {
        content: (200.0, 5000.0),
        shrinking: true,
        ..within_card(count, 120.0, 320.0)
    });
    let panel = bounds(cx, "popover-content");
    let child = bounds(cx, "shrinking");
    assert!(panel.size.height <= card().size.height);
    assert!(
        child.bottom() <= panel.bottom(),
        "{child:?} leaves {panel:?}"
    );
}

fn move_to(cx: &mut VisualTestContext, position: Point<Pixels>) {
    cx.simulate_mouse_move(position, None, Modifiers::default());
}

#[gpui::test]
fn leaving_trigger_and_content_runs_on_leave_once(cx: &mut TestAppContext) {
    let (cx, _, view) = host(cx, |count| within_card(count, 120.0, 320.0));
    let left = view.read_with(cx, |host, _| host.left.clone());
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    move_to(cx, trigger.center());
    move_to(cx, content.center());
    assert_eq!(left.get(), 0, "inside trigger and content");
    move_to(cx, point(px(700.), px(500.)));
    move_to(cx, point(px(710.), px(510.)));
    assert_eq!(left.get(), 1);
    move_to(cx, trigger.center());
    move_to(cx, point(px(700.), px(500.)));
    assert_eq!(left.get(), 2, "re-entering arms it again");
}

#[gpui::test]
fn crossing_the_gap_between_trigger_and_content_is_not_leaving(cx: &mut TestAppContext) {
    let (cx, _, view) = host(cx, |count| within_card(count, 120.0, 320.0));
    let left = view.read_with(cx, |host, _| host.left.clone());
    let trigger = bounds(cx, "popover-trigger");
    let content = bounds(cx, "popover-content");
    move_to(cx, trigger.center());
    let gap = point(trigger.center().x, (trigger.top() + content.bottom()) / 2.0);
    move_to(cx, gap);
    assert_eq!(left.get(), 0);
}

#[gpui::test]
fn a_closed_popover_never_runs_on_leave(cx: &mut TestAppContext) {
    let (cx, _, view) = host(cx, |count| Host {
        open: false,
        ..within_card(count, 120.0, 320.0)
    });
    let left = view.read_with(cx, |host, _| host.left.clone());
    move_to(cx, point(px(700.), px(500.)));
    assert_eq!(left.get(), 0);
}
