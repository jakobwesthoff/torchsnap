// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    Bounds, Context, InteractiveElement, IntoElement, Modifiers, ParentElement, Render,
    StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext, div, point, px,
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
    match_width: bool,
}

impl Host {
    fn at(x: f32, y: f32, dismissed: &Count) -> Self {
        Self {
            x,
            y,
            open: true,
            content: CONTENT,
            dismissed: dismissed.clone(),
            match_width: false,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let dismissed = self.dismissed.clone();
        let (width, height) = self.content;
        div().size_full().child(
            div().absolute().left(px(self.x)).top(px(self.y)).child(
                Popover::new("popover")
                    .open(self.open)
                    .content_height(height)
                    .match_trigger_width(self.match_width)
                    .on_dismiss(move |_, _| dismissed.bump())
                    .trigger(
                        div()
                            .id("trigger")
                            .tab_stop(true)
                            .focusable()
                            .debug_selector(|| "popover-trigger".into())
                            .w(px(TRIGGER.0))
                            .h(px(TRIGGER.1)),
                    )
                    .child(
                        div()
                            .debug_selector(|| "inner".into())
                            .w(px(width))
                            .h(px(height)),
                    ),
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

fn at(top: f32, bottom: f32, wanted: f32) -> Placement {
    place(top, bottom, 600.0, wanted, GAP, MARGIN)
}

#[test]
fn content_that_fits_below_opens_below_at_its_full_height() {
    assert_eq!(
        at(100.0, 128.0, 200.0),
        Placement {
            side: Side::Below,
            max_height: 200.0
        }
    );
}

#[test]
fn content_that_does_not_fit_below_flips_above_when_there_is_room() {
    assert_eq!(
        at(400.0, 428.0, 300.0),
        Placement {
            side: Side::Above,
            max_height: 300.0
        }
    );
}

#[test]
fn content_that_fits_neither_side_takes_the_roomier_side_capped() {
    // Below: 600 - 8 - (428 + 4) = 160. Above: 400 - 4 - 8 = 388.
    assert_eq!(
        at(400.0, 428.0, 500.0),
        Placement {
            side: Side::Above,
            max_height: 388.0
        }
    );
    // Below: 600 - 8 - (110 + 4) = 478. Above: 80 - 4 - 8 = 68.
    assert_eq!(
        at(80.0, 110.0, 800.0),
        Placement {
            side: Side::Below,
            max_height: 478.0
        }
    );
}

#[test]
fn equal_room_prefers_below() {
    // Below: 600 - 8 - (308 + 4) = 280. Above: 292 - 4 - 8 = 280.
    let placement = place(292.0, 308.0, 600.0, 900.0, GAP, MARGIN);
    assert_eq!(placement.side, Side::Below);
}

#[test]
fn a_trigger_with_no_room_on_either_side_gets_zero_height_not_negative() {
    let placement = place(0.0, 600.0, 600.0, 100.0, GAP, MARGIN);
    assert_eq!(placement.max_height, 0.0);
}

#[test]
fn zero_wanted_height_stays_zero() {
    assert_eq!(at(100.0, 128.0, 0.0).max_height, 0.0);
}
