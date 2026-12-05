// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, InteractiveElement, Modifiers, MouseButton, ParentElement, Styled, TestAppContext,
    VisualTestContext, point, px,
};

use super::*;
use crate::controls::testing::{Count, focus_first_tab_stop, press, ring_pixels};
use crate::test_support::{laid_out_height, probe};

#[test]
fn snap_table() {
    // (value, min, max, step, expected)
    let cases = [
        (5.0, 0.0, 10.0, 1.0, 5.0),
        (5.4, 0.0, 10.0, 1.0, 5.0),
        (5.5, 0.0, 10.0, 1.0, 6.0),
        (-3.0, 0.0, 10.0, 1.0, 0.0),
        (99.0, 0.0, 10.0, 1.0, 10.0),
        // The grid starts at min, not at zero.
        (12.0, 7.0, 30.0, 5.0, 12.0),
        (14.0, 7.0, 30.0, 5.0, 12.0),
        // 32 is the last grid point of 7, 12, 17, 22, 27, 32 under 33.
        (33.0, 7.0, 33.0, 5.0, 32.0),
        // Fractional steps carry no float noise.
        (0.3, 0.0, 1.0, 0.1, 0.3),
        (0.1 + 0.2, 0.0, 1.0, 0.1, 0.3),
        // No usable step: any value in range stays.
        (2.345, 0.0, 10.0, 0.0, 2.345),
        (2.345, 0.0, 10.0, -1.0, 2.345),
        (2.345, 0.0, 10.0, f64::NAN, 2.345),
        // Degenerate ranges give min.
        (5.0, 3.0, 3.0, 1.0, 3.0),
        (5.0, 9.0, 3.0, 1.0, 9.0),
        (5.0, f64::NAN, 3.0, 1.0, f64::NAN),
    ];
    for (value, min, max, step, expected) in cases {
        let got = snap(value, min, max, step);
        let same = got == expected || (got.is_nan() && expected.is_nan());
        assert!(same, "snap({value}, {min}, {max}, {step}) = {got}");
    }
}

#[test]
fn fraction_table() {
    assert_eq!(fraction(0.0, 0.0, 10.0), 0.0);
    assert_eq!(fraction(5.0, 0.0, 10.0), 0.5);
    assert_eq!(fraction(10.0, 0.0, 10.0), 1.0);
    assert_eq!(fraction(20.0, 0.0, 10.0), 1.0);
    assert_eq!(fraction(-5.0, 0.0, 10.0), 0.0);
    assert_eq!(fraction(15.0, 10.0, 20.0), 0.5);
    assert_eq!(fraction(4.0, 4.0, 4.0), 0.0);
    assert_eq!(fraction(4.0, f64::NAN, 4.0), 0.0);
}

#[test]
fn a_pointer_fraction_becomes_a_snapped_value() {
    assert_eq!(value_at(0.0, 0.0, 100.0, 10.0), 0.0);
    assert_eq!(value_at(0.26, 0.0, 100.0, 10.0), 30.0);
    assert_eq!(value_at(1.0, 0.0, 100.0, 10.0), 100.0);
    assert_eq!(value_at(1.7, 0.0, 100.0, 10.0), 100.0);
    assert_eq!(value_at(-0.3, 0.0, 100.0, 10.0), 0.0);
    assert_eq!(value_at(0.5, 1.0, 365.0, 1.0), 183.0);
}

#[test]
fn key_table() {
    // (key, value, min, max, step, expected)
    let cases = [
        ("right", 5.0, 0.0, 10.0, 1.0, Some(6.0)),
        ("up", 5.0, 0.0, 10.0, 1.0, Some(6.0)),
        ("left", 5.0, 0.0, 10.0, 1.0, Some(4.0)),
        ("down", 5.0, 0.0, 10.0, 1.0, Some(4.0)),
        ("right", 10.0, 0.0, 10.0, 1.0, Some(10.0)),
        ("left", 0.0, 0.0, 10.0, 1.0, Some(0.0)),
        ("home", 5.0, 2.0, 10.0, 1.0, Some(2.0)),
        ("end", 5.0, 2.0, 10.0, 1.0, Some(10.0)),
        // End lands on the last grid point.
        ("end", 5.0, 7.0, 33.0, 5.0, Some(32.0)),
        // A value off the grid steps to a grid point.
        ("right", 12.5, 0.0, 100.0, 5.0, Some(15.0)),
        // Without a grid a key moves a hundredth of the range.
        ("right", 50.0, 0.0, 100.0, 0.0, Some(51.0)),
        ("a", 5.0, 0.0, 10.0, 1.0, None),
        ("enter", 5.0, 0.0, 10.0, 1.0, None),
    ];
    for (key, value, min, max, step, expected) in cases {
        assert_eq!(
            key_target(key, value, min, max, step),
            expected,
            "{key} at {value} in {min}..={max} by {step}"
        );
    }
}

// The page rule: a page is a tenth of the range in whole steps, at
// least one step and at most ten. Without a grid it is a tenth of the
// range. Each test below covers one consequence of that rule.

/// Checks `(key, value, min, max, step, expected)` rows of page keys.
fn assert_pages(cases: &[(&str, f64, f64, f64, f64, f64)]) {
    for &(key, value, min, max, step, expected) in cases {
        assert_eq!(
            key_target(key, value, min, max, step),
            Some(expected),
            "{key} at {value} in {min}..={max} by {step}"
        );
    }
}

#[test]
fn page_keys_move_a_tenth_of_the_range_in_whole_steps() {
    assert_pages(&[
        ("pageup", 50.0, 0.0, 100.0, 1.0, 60.0),
        ("pagedown", 50.0, 0.0, 100.0, 1.0, 40.0),
        // The settings slider of the history: 1..90 holds 8 steps of
        // a tenth, as floor(89 / 10).
        ("pageup", 1.0, 1.0, 90.0, 1.0, 9.0),
    ]);
}

#[test]
fn page_keys_stop_at_the_ends() {
    assert_pages(&[
        ("pageup", 95.0, 0.0, 100.0, 1.0, 100.0),
        ("pagedown", 5.0, 0.0, 100.0, 1.0, 0.0),
        ("pageup", 100.0, 0.0, 100.0, 1.0, 100.0),
    ]);
}

#[test]
fn page_keys_move_one_step_on_a_coarse_grid() {
    assert_pages(&[
        ("pageup", 25.0, 0.0, 100.0, 25.0, 50.0),
        ("pagedown", 50.0, 0.0, 100.0, 25.0, 25.0),
        ("pageup", 100.0, 0.0, 100.0, 25.0, 100.0),
        // A step wider than the range still moves to its one grid
        // point, which is where the slider already is.
        ("pageup", 0.0, 0.0, 10.0, 25.0, 0.0),
    ]);
}

#[test]
fn page_keys_move_at_most_ten_steps_on_a_fine_grid() {
    assert_pages(&[
        ("pageup", 0.0, 0.0, 1000.0, 1.0, 10.0),
        ("pagedown", 500.0, 0.0, 1000.0, 1.0, 490.0),
        ("pageup", 50.0, 0.0, 100.0, 5.0, 60.0),
        // 100 / 10 / 3 is 3.33: three whole steps.
        ("pageup", 0.0, 0.0, 100.0, 3.0, 9.0),
    ]);
}

#[test]
fn page_keys_start_from_the_next_grid_point_for_an_off_grid_value() {
    assert_pages(&[
        ("pageup", 12.5, 0.0, 100.0, 5.0, 20.0),
        ("pagedown", 12.5, 0.0, 100.0, 5.0, 5.0),
        // The grid starts at min: 30 sits at position 4.6.
        ("pageup", 30.0, 7.0, 107.0, 5.0, 37.0),
    ]);
}

#[test]
fn page_keys_carry_no_float_noise() {
    assert_pages(&[
        ("pageup", 2.5, 0.0, 10.0, 0.1, 3.5),
        // 0.7 / 10 / 0.01 is 6.999999999999999, which must still count
        // seven steps.
        ("pageup", 0.0, 0.0, 0.7, 0.01, 0.07),
    ]);
}

#[test]
fn page_keys_without_a_grid_move_a_tenth_of_the_range() {
    assert_pages(&[
        ("pageup", 50.0, 0.0, 100.0, 0.0, 60.0),
        ("pagedown", 50.0, 0.0, 200.0, 0.0, 30.0),
    ]);
}

// =====================================================
// The control
// =====================================================

/// What a slider under test was shown and asked.
#[derive(Clone, Default)]
struct Log {
    value: Rc<Cell<f64>>,
    id: Rc<RefCell<&'static str>>,
    asked: Rc<RefCell<Vec<f64>>>,
    formatted: Rc<RefCell<Vec<f64>>>,
}

impl Log {
    fn showing(value: f64) -> Self {
        let log = Self::default();
        log.value.set(value);
        *log.id.borrow_mut() = "volume";
        log
    }

    fn asked(&self) -> Vec<f64> {
        self.asked.borrow().clone()
    }

    fn last_formatted(&self) -> Option<f64> {
        self.formatted.borrow().last().copied()
    }

    /// A slider from 0 to 100 that shows the logged value and logs
    /// what it is asked to become and what it formats.
    fn slider(&self) -> Slider {
        let (asked, formatted) = (self.asked.clone(), self.formatted.clone());
        let id = *self.id.borrow();
        Slider::new(id, self.value.get(), 0.0, 100.0, "Volume")
            .format(move |value| {
                formatted.borrow_mut().push(value);
                format!("{value}")
            })
            .on_change(move |value, _, _| asked.borrow_mut().push(*value))
    }

    /// The caller accepting a value: it becomes the shown one.
    fn accept(&self, cx: &mut VisualTestContext) {
        if let Some(value) = self.asked.borrow().last() {
            self.value.set(*value);
        }
        self.redraw(cx);
    }

    fn redraw(&self, cx: &mut VisualTestContext) {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// The slider in a 300 px wide row, the width the probe stretches to
/// the card otherwise.
fn wide(slider: Slider) -> AnyElement {
    div()
        .w(px(300.))
        .child(div().debug_selector(|| "target".into()).child(slider))
        .into_any_element()
}

fn open<'a>(cx: &'a mut TestAppContext, log: &Log) -> &'a mut VisualTestContext {
    let log = log.clone();
    probe(cx, move || wide(log.slider())).1
}

/// The x of the pointer at `fraction` of the way along the thumb's
/// travel, and the y of the track's middle.
fn at(cx: &mut VisualTestContext, fraction: f32) -> gpui::Point<gpui::Pixels> {
    let track = cx
        .debug_bounds("slider-track")
        .expect("the track is laid out");
    let travel = f32::from(track.size.width) - Slider::THUMB;
    point(
        track.origin.x + px(Slider::THUMB / 2.0 + fraction * travel),
        track.center().y,
    )
}

fn press_at(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::default());
}

fn move_to(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_move(position, MouseButton::Left, Modifiers::default());
}

fn release_at(cx: &mut VisualTestContext, position: gpui::Point<gpui::Pixels>) {
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::default());
}

#[gpui::test]
fn the_slider_takes_its_fixed_height(cx: &mut TestAppContext) {
    let log = Log::showing(30.0);
    let height = laid_out_height(cx, move || wide(log.slider()));
    assert_eq!(height, Slider::HEIGHT);
}

#[gpui::test]
fn the_track_fills_the_row_next_to_the_value_text(cx: &mut TestAppContext) {
    let cx = open(cx, &Log::showing(30.0));
    let track = cx.debug_bounds("slider-track").expect("laid out");
    let width = f32::from(track.size.width);
    assert!(width > 200.0 && width < 300.0, "the track is {width} wide");
}

#[gpui::test]
fn the_value_text_is_the_formatted_value(cx: &mut TestAppContext) {
    let log = Log::showing(30.0);
    open(cx, &log);
    assert_eq!(log.last_formatted(), Some(30.0));
}

#[gpui::test]
fn a_value_outside_the_range_shows_clamped(cx: &mut TestAppContext) {
    let log = Log::showing(250.0);
    open(cx, &log);
    assert_eq!(log.last_formatted(), Some(100.0));
}

#[gpui::test]
fn a_click_on_the_track_reports_the_value_under_the_pointer(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let position = at(cx, 0.5);
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(log.asked(), [50.0]);
}

#[gpui::test]
fn the_thumb_centre_is_where_the_value_sits(cx: &mut TestAppContext) {
    for (value, fraction) in [(0.0, 0.0), (25.0, 0.25), (50.0, 0.5), (100.0, 1.0)] {
        let log = Log::showing(value);
        let cx = open(cx, &log);
        let thumb = cx
            .debug_bounds("slider-thumb")
            .expect("the thumb is laid out");
        let expected = at(cx, fraction).x;
        let off = f32::from(thumb.center().x - expected).abs();
        assert!(off < 0.5, "at {value} the thumb is {off} px off");
        assert_eq!(f32::from(thumb.size.width), Slider::THUMB);
    }
}

#[gpui::test]
fn the_thumb_and_the_rail_are_centred_across_the_track(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    let track = cx.debug_bounds("slider-track").expect("the track");
    let thumb = cx.debug_bounds("slider-thumb").expect("the thumb");
    let off = f32::from(thumb.center().y - track.center().y).abs();
    assert!(
        off < 0.5,
        "the thumb is {off} points off the track's middle"
    );
}

#[gpui::test]
fn a_click_focuses_the_slider_for_the_keys(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let position = at(cx, 0.5);
    cx.simulate_click(position, Modifiers::default());
    log.accept(cx);
    press(cx, "right");
    assert_eq!(log.asked(), [50.0, 51.0]);
}

#[gpui::test]
fn a_click_on_the_shown_value_reports_nothing(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    let position = at(cx, 0.5);
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(log.asked(), Vec::<f64>::new());
}

#[gpui::test]
fn a_drag_reports_once_on_release_and_shows_the_value_meanwhile(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let start = at(cx, 0.1);
    press_at(cx, start);
    let middle = at(cx, 0.4);
    move_to(cx, middle);
    assert_eq!(log.last_formatted(), Some(40.0));
    let far = at(cx, 0.8);
    move_to(cx, far);
    assert_eq!(log.last_formatted(), Some(80.0));
    assert_eq!(
        log.asked(),
        Vec::<f64>::new(),
        "nothing is reported while dragging"
    );
    release_at(cx, far);
    assert_eq!(log.asked(), [80.0]);
}

#[gpui::test]
fn dragging_past_the_ends_stops_at_min_and_max(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let start = at(cx, 0.5);
    press_at(cx, start);
    let beyond = point(at(cx, 1.0).x + px(500.), at(cx, 1.0).y);
    move_to(cx, beyond);
    release_at(cx, beyond);
    let before = point(at(cx, 0.0).x - px(500.), at(cx, 0.0).y);
    press_at(cx, start);
    move_to(cx, before);
    release_at(cx, before);
    assert_eq!(log.asked(), [100.0, 0.0]);
}

#[gpui::test]
fn a_release_outside_the_window_ends_the_drag(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let start = at(cx, 0.2);
    press_at(cx, start);
    let target = at(cx, 0.6);
    move_to(cx, target);
    // The next move arrives without a pressed button: the button came
    // up where the window could not see it.
    cx.simulate_mouse_move(target, None, Modifiers::default());
    assert_eq!(log.asked(), [60.0]);
    let later = at(cx, 0.9);
    move_to(cx, later);
    assert_eq!(log.asked(), [60.0], "the drag is over");
}

#[gpui::test]
fn a_drag_snaps_to_the_step(cx: &mut TestAppContext) {
    let log = Log::showing(0.0);
    let asked = log.asked.clone();
    let (_, cx) = probe(cx, move || {
        let asked = asked.clone();
        wide(
            Slider::new("s", 0.0, 0.0, 100.0, "S")
                .step(25.0)
                .on_change(move |value, _, _| asked.borrow_mut().push(*value)),
        )
    });
    let position = at(cx, 0.4);
    cx.simulate_click(position, Modifiers::default());
    assert_eq!(log.asked(), [50.0]);
}

#[gpui::test]
fn arrow_keys_step_and_report_each_press(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    for (key, expected) in [
        ("right", 51.0),
        ("right", 52.0),
        ("left", 51.0),
        ("up", 52.0),
        ("down", 51.0),
    ] {
        press(cx, key);
        assert_eq!(log.asked().last(), Some(&expected), "after {key}");
        log.accept(cx);
    }
    assert_eq!(log.asked().len(), 5);
}

#[gpui::test]
fn home_and_end_jump_to_the_ends(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    press(cx, "home");
    log.accept(cx);
    press(cx, "end");
    assert_eq!(log.asked(), [0.0, 100.0]);
}

#[gpui::test]
fn page_keys_step_and_report_each_press(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    press(cx, "pageup");
    log.accept(cx);
    press(cx, "pagedown");
    log.accept(cx);
    press(cx, "pagedown");
    assert_eq!(log.asked(), [60.0, 50.0, 40.0]);
}

#[gpui::test]
fn a_page_key_on_a_coarse_grid_reports_one_step(cx: &mut TestAppContext) {
    let log = Log::showing(0.0);
    let asked = log.asked.clone();
    let (_, cx) = probe(cx, move || {
        let asked = asked.clone();
        wide(
            Slider::new("s", 0.0, 0.0, 100.0, "S")
                .step(25.0)
                .on_change(move |value, _, _| asked.borrow_mut().push(*value)),
        )
    });
    focus_first_tab_stop(cx);
    press(cx, "pageup");
    assert_eq!(log.asked(), [25.0]);
}

#[gpui::test]
fn a_page_key_at_a_limit_reports_nothing(cx: &mut TestAppContext) {
    let log = Log::showing(100.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    press(cx, "pageup");
    assert_eq!(log.asked(), Vec::<f64>::new());
}

#[gpui::test]
fn a_page_key_with_a_command_modifier_is_left_alone(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    press(cx, "cmd-pageup");
    press(cx, "ctrl-pagedown");
    press(cx, "alt-pageup");
    assert_eq!(log.asked(), Vec::<f64>::new());
}

#[gpui::test]
fn a_key_at_a_limit_reports_nothing(cx: &mut TestAppContext) {
    let log = Log::showing(100.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    press(cx, "right");
    press(cx, "end");
    assert_eq!(log.asked(), Vec::<f64>::new());
}

#[gpui::test]
fn other_keys_report_nothing(cx: &mut TestAppContext) {
    let log = Log::showing(50.0);
    let cx = open(cx, &log);
    focus_first_tab_stop(cx);
    for key in ["a", "enter", "space"] {
        press(cx, key);
    }
    assert_eq!(log.asked(), Vec::<f64>::new());
}

#[gpui::test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn a_disabled_slider_reports_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            wide(
                Slider::new("s", 50.0, 0.0, 100.0, "S")
                    .disabled(true)
                    .on_change(move |_, _, _| count.bump()),
            )
        }
    });
    let position = at(cx, 0.9);
    press_at(cx, position);
    move_to(cx, position);
    release_at(cx, position);
    focus_first_tab_stop(cx);
    press(cx, "right");
    press(cx, "end");
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || {
            Slider::new("s", 50.0, 0.0, 100.0, "S")
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
#[cfg_attr(
    not(target_os = "macos"),
    ignore = "needs the macOS screenshot harness, see 01M8AC4Q09H5QT3HCNJJA67E5C-run-the-screenshot-harness-and-its-tests-on-linux.md"
)]
fn the_slider_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(
        || Slider::new("s", 50.0, 0.0, 100.0, "S").into_any_element(),
        1,
    );
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[gpui::test]
fn a_drag_in_progress_is_gone_when_the_id_changes(cx: &mut TestAppContext) {
    let log = Log::showing(10.0);
    let cx = open(cx, &log);
    let position = at(cx, 0.7);
    press_at(cx, position);
    assert_eq!(log.last_formatted(), Some(70.0));
    log.redraw(cx);
    assert_eq!(
        log.last_formatted(),
        Some(70.0),
        "the drag survives a re-render"
    );
    *log.id.borrow_mut() = "other";
    log.redraw(cx);
    assert_eq!(log.last_formatted(), Some(10.0));
}

#[test]
fn the_slider_has_the_slider_role_and_its_label() {
    assert_eq!(
        Slider::new("s", 1.0, 0.0, 2.0, "Volume").accessible(),
        &Accessible::labelled(Role::Slider, "Volume")
    );
}
