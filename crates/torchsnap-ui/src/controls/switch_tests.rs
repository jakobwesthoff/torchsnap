// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::TestAppContext;

use super::*;
use crate::controls::testing::{Count, click, focus_first_tab_stop, press, ring_pixels, target};
use crate::test_support::{laid_out_height, probe};
use crate::theme::Theme;
use gpui::{VisualTestContext, WindowAppearance};
use std::cell::Cell;

/// Where the thumb's left edge sits inside the track, for a switch at
/// rest and for one that has just been toggled.
const THUMB_OFF: f32 = Switch::INSET;
const THUMB_ON: f32 = Switch::WIDTH - Switch::THUMB - Switch::INSET;

fn thumb_left(cx: &mut VisualTestContext) -> f32 {
    let track = cx.debug_bounds("probe").expect("laid out");
    let thumb = cx
        .debug_bounds(Switch::THUMB_SELECTOR)
        .expect("the thumb is drawn");
    f32::from(thumb.origin.x - track.origin.x)
}

/// A window showing a switch that follows `checked`, with Reduce
/// Motion set as given.
fn toggling<'a>(
    cx: &'a mut TestAppContext,
    reduce_motion: bool,
    checked: &Rc<Cell<bool>>,
) -> &'a mut VisualTestContext {
    cx.update(|cx| {
        Theme::force(WindowAppearance::Light, cx);
        Theme::set_reduce_motion(reduce_motion, cx);
    });
    let checked = checked.clone();
    probe(cx, move || {
        Switch::new("s", checked.get(), "Enabled").into_any_element()
    })
    .1
}

fn redraw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

/// A thumb resting at the end that `checked` names.
fn resting(checked: bool) -> Tween {
    Tween::new(if checked { 1.0 } else { 0.0 })
}

#[test]
fn a_slide_runs_from_one_end_to_the_other_in_its_time() {
    let start = Instant::now();
    let mut thumb = resting(false);
    assert_eq!(
        thumb_position(&mut thumb, false, SLIDE_DURATION, start),
        (0.0, false)
    );
    let (position, sliding) = thumb_position(&mut thumb, true, SLIDE_DURATION, start);
    assert_eq!((position, sliding), (0.0, true));
    let (middle, sliding) =
        thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION / 2);
    assert!(sliding && middle > 0.5 && middle < 1.0, "{middle}");
    assert_eq!(
        thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION),
        (1.0, false)
    );
    assert_eq!(
        thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION * 3),
        (1.0, false)
    );
}

#[test]
fn a_toggle_mid_slide_turns_around_from_where_the_thumb_is() {
    let start = Instant::now();
    let mut thumb = resting(false);
    thumb_position(&mut thumb, true, SLIDE_DURATION, start);
    let (middle, _) = thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION / 2);
    let (turned, sliding) = thumb_position(
        &mut thumb,
        false,
        SLIDE_DURATION,
        start + SLIDE_DURATION / 2,
    );
    assert!(sliding);
    assert_eq!(turned, middle);
    assert_eq!(
        thumb_position(
            &mut thumb,
            false,
            SLIDE_DURATION,
            start + SLIDE_DURATION * 2
        ),
        (0.0, false)
    );
}

#[test]
fn reduced_motion_puts_the_thumb_at_its_end_without_frames() {
    let start = Instant::now();
    let mut thumb = resting(false);
    assert_eq!(
        thumb_position(&mut thumb, true, Duration::ZERO, start),
        (1.0, false)
    );
    assert_eq!(
        thumb_position(&mut thumb, false, Duration::ZERO, start),
        (0.0, false)
    );
    // Motion turned on again in the middle of nothing starts no slide.
    assert_eq!(
        thumb_position(&mut thumb, false, SLIDE_DURATION, start),
        (0.0, false)
    );
}

#[test]
fn reduced_motion_in_the_middle_of_a_slide_ends_it_at_once() {
    let start = Instant::now();
    let mut thumb = resting(false);
    thumb_position(&mut thumb, true, SLIDE_DURATION, start);
    thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION / 4);
    assert_eq!(
        thumb_position(&mut thumb, true, Duration::ZERO, start + SLIDE_DURATION / 2),
        (1.0, false)
    );
}

#[test]
fn a_repeated_render_does_not_restart_the_slide() {
    let start = Instant::now();
    let mut thumb = resting(false);
    thumb_position(&mut thumb, true, SLIDE_DURATION, start);
    let (middle, _) = thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION / 2);
    let (again, sliding) =
        thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION / 2);
    assert_eq!((again, sliding), (middle, true));
    assert_eq!(
        thumb_position(&mut thumb, true, SLIDE_DURATION, start + SLIDE_DURATION),
        (1.0, false)
    );
}

#[gpui::test]
fn a_switch_at_rest_has_its_thumb_at_the_end_of_its_state(cx: &mut TestAppContext) {
    for (checked, expected) in [(false, THUMB_OFF), (true, THUMB_ON)] {
        let state = Rc::new(Cell::new(checked));
        let cx = toggling(cx, false, &state);
        assert_eq!(thumb_left(cx), expected, "checked {checked}");
    }
}

#[gpui::test]
fn the_thumb_slides_from_its_old_place_when_motion_is_allowed(cx: &mut TestAppContext) {
    let state = Rc::new(Cell::new(false));
    let cx = toggling(cx, false, &state);
    state.set(true);
    redraw(cx);
    let left = thumb_left(cx);
    assert!(
        left < THUMB_ON,
        "the slide has only begun, the thumb is at {left}"
    );
}

#[gpui::test]
fn a_slide_follows_the_executor_clock(cx: &mut TestAppContext) {
    let state = Rc::new(Cell::new(false));
    let cx = toggling(cx, false, &state);
    state.set(true);
    // The slide's clock starts at the first frame that shows the new
    // value.
    redraw(cx);
    assert_eq!(thumb_left(cx), THUMB_OFF);
    cx.executor().advance_clock(SLIDE_DURATION / 2);
    redraw(cx);
    let middle = thumb_left(cx);
    assert!(
        middle > THUMB_OFF && middle < THUMB_ON,
        "half way through the slide the thumb is at {middle}"
    );
    cx.executor().advance_clock(SLIDE_DURATION);
    redraw(cx);
    assert_eq!(thumb_left(cx), THUMB_ON);
    // Frames asked for while the slide ran are delivered first; the
    // one drawn after them asks for none.
    cx.update(|window, cx| window.simulate_next_frame(cx));
    redraw(cx);
    let idle = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(idle, 0, "a finished slide still asks for frames");
}

#[gpui::test]
fn the_thumb_is_at_its_end_at_once_when_motion_is_reduced(cx: &mut TestAppContext) {
    let state = Rc::new(Cell::new(false));
    let cx = toggling(cx, true, &state);
    state.set(true);
    redraw(cx);
    assert_eq!(thumb_left(cx), THUMB_ON);
    state.set(false);
    redraw(cx);
    assert_eq!(thumb_left(cx), THUMB_OFF);
}

/// A switch showing `checked` that records what it is asked to become.
fn recording(checked: bool, asked: &Rc<std::cell::RefCell<Vec<bool>>>) -> Switch {
    let asked = asked.clone();
    Switch::new("enabled", checked, "Enabled")
        .on_change(move |value, _, _| asked.borrow_mut().push(*value))
}

fn asked() -> Rc<std::cell::RefCell<Vec<bool>>> {
    Rc::default()
}

#[gpui::test]
fn the_switch_takes_its_fixed_size(cx: &mut TestAppContext) {
    let (_, cx) = probe(cx, || target(Switch::new("s", false, "Enabled")));
    let bounds = cx.debug_bounds("target").expect("laid out");
    assert_eq!(f32::from(bounds.size.width), Switch::WIDTH);
    assert_eq!(
        f32::from(bounds.size.height),
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
    let height = laid_out_height(cx, || Switch::new("s", true, "Enabled").into_any_element());
    assert_eq!(
        height,
        f32::from(crate::theme::Metrics::standard().control_sm)
    );
}

#[gpui::test]
fn a_click_asks_for_the_opposite_value(cx: &mut TestAppContext) {
    for shown in [false, true] {
        let asked = asked();
        let (_, cx) = probe(cx, {
            let asked = asked.clone();
            move || target(recording(shown, &asked))
        });
        click(cx);
        assert_eq!(*asked.borrow(), [!shown]);
    }
}

#[gpui::test]
fn enter_and_space_ask_for_the_opposite_value(cx: &mut TestAppContext) {
    let asked = asked();
    let (_, cx) = probe(cx, {
        let asked = asked.clone();
        move || target(recording(true, &asked))
    });
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(*asked.borrow(), [false, false]);
}

#[gpui::test]
fn a_disabled_switch_asks_for_nothing_and_takes_no_focus(cx: &mut TestAppContext) {
    let count = Count::default();
    let (_, cx) = probe(cx, {
        let count = count.clone();
        move || {
            let count = count.clone();
            target(
                Switch::new("s", false, "Enabled")
                    .disabled(true)
                    .on_change(move |_, _, _| count.bump()),
            )
        }
    });
    click(cx);
    focus_first_tab_stop(cx);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(count.get(), 0);
    let (before, after) = ring_pixels(
        || {
            Switch::new("s", false, "Enabled")
                .disabled(true)
                .into_any_element()
        },
        1,
    );
    assert_eq!(before, after, "a disabled control takes no focus ring");
}

#[test]
fn the_switch_is_a_tab_stop_and_shows_the_focus_ring() {
    let (before, after) = ring_pixels(|| Switch::new("s", false, "Enabled").into_any_element(), 1);
    assert!(
        after > before,
        "{before} ring pixels before Tab, {after} after"
    );
}

#[test]
fn the_switch_has_the_switch_role_and_its_label() {
    assert_eq!(
        Switch::new("s", true, "Enabled").accessible(),
        &Accessible::labelled(Role::Switch, "Enabled")
    );
}

/// Whether the last frame painted a quad with `colour` as its solid
/// background.
fn paints(cx: &mut VisualTestContext, colour: gpui::Hsla) -> bool {
    cx.update(|window, _| {
        crate::test_support::quads::painted_quads(window)
            .iter()
            .any(|quad| quad.background.as_solid() == Some(colour))
    })
}

#[gpui::test]
fn the_off_track_is_the_track_colour_and_the_on_track_the_accent(cx: &mut TestAppContext) {
    for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
        for checked in [false, true] {
            let palette = cx.update(|cx| {
                Theme::force(appearance, cx);
                theme::palette(cx)
            });
            let (expected, other) = if checked {
                (palette.accent, palette.track)
            } else {
                (palette.track, palette.accent)
            };
            let (_, cx) = probe(cx, move || {
                Switch::new("s", checked, "Enabled").into_any_element()
            });
            assert!(paints(cx, expected), "{appearance:?}, checked {checked}");
            assert!(
                !paints(cx, other),
                "{appearance:?}, checked {checked}: the other state's colour"
            );
        }
    }
}
