// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{
    InteractiveElement, IntoElement, Modifiers, ParentElement, StatefulInteractiveElement, Styled,
    TestAppContext, div, px,
};

use super::*;
use crate::controls::testing::{click, focus_first_tab_stop, press, target};
use crate::test_support::probe;

fn undo() -> TooltipButton {
    TooltipButton::new(
        "undo-tip",
        "Undo this change before it takes effect",
        Button::new("undo", "Undo"),
    )
}

/// Draws a frame without any input, as a re-render by the owner does.
fn redraw(cx: &mut gpui::VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn keyboard_focus_shows_the_tooltip(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(undo()));
    assert!(cx.debug_bounds("tooltip").is_none());
    focus_first_tab_stop(cx);
    redraw(cx);
    redraw(cx);
    assert!(
        cx.debug_bounds("tooltip").is_some(),
        "no tooltip for the focused button"
    );
}

#[gpui::test]
fn the_tooltip_sits_below_the_button(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(undo()));
    focus_first_tab_stop(cx);
    redraw(cx);
    redraw(cx);
    let button = cx.debug_bounds("target").expect("the button");
    let tooltip = cx.debug_bounds("tooltip").expect("the tooltip");
    assert!(tooltip.top() >= button.bottom());
    assert_eq!(tooltip.left(), button.left());
}

#[gpui::test]
fn a_click_focuses_the_button_without_a_tooltip(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(undo()));
    click(cx);
    redraw(cx);
    redraw(cx);
    assert!(cx.debug_bounds("tooltip").is_none());
}

#[gpui::test]
fn escape_hides_the_tooltip_until_focus_comes_back(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(undo()));
    focus_first_tab_stop(cx);
    redraw(cx);
    redraw(cx);
    assert!(cx.debug_bounds("tooltip").is_some());
    press(cx, "escape");
    redraw(cx);
    assert!(cx.debug_bounds("tooltip").is_none());
}

#[gpui::test]
fn the_pointer_still_shows_the_tooltip(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(undo()));
    let button = cx.debug_bounds("target").expect("the button");
    cx.simulate_mouse_move(button.center(), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    assert!(cx.debug_bounds("tooltip").is_some());
}

#[test]
fn a_wide_window_leaves_the_cap_alone() {
    assert_eq!(max_width_for(1024.0), Tooltip::MAX_WIDTH);
}

#[test]
fn a_narrow_window_keeps_its_margins_free() {
    assert_eq!(max_width_for(200.0), 200.0 - 2.0 * Tooltip::WINDOW_MARGIN);
}

#[test]
fn a_window_smaller_than_the_margins_gives_zero() {
    assert_eq!(max_width_for(10.0), 0.0);
}

#[gpui::test]
fn a_tooltip_near_the_right_edge_stays_inside_the_window(cx: &mut TestAppContext) {
    const LONG: &str = "Starts Torchsnap when you log in, so the launcher is ready the first time you press the hotkey";
    let (_, cx) = probe(cx, || {
        div()
            .child(
                div()
                    .id("target")
                    .debug_selector(|| "target".into())
                    .ml(px(990.))
                    .size(px(30.))
                    .tooltip(Tooltip::text(LONG)),
            )
            .into_any_element()
    });
    let window_width = cx.update(|window, _| f32::from(window.viewport_size().width));
    let target = cx.debug_bounds("target").expect("the target");
    cx.simulate_mouse_move(target.center(), None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(2));
    cx.run_until_parked();
    let tooltip = cx
        .debug_bounds("tooltip")
        .expect("the tooltip shows on hover");
    assert!(f32::from(tooltip.left()) >= 0.0, "{tooltip:?}");
    assert!(f32::from(tooltip.right()) <= window_width, "{tooltip:?}");
    assert!(f32::from(tooltip.size.width) <= Tooltip::MAX_WIDTH);
}
