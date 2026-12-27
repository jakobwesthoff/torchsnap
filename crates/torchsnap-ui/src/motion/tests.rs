// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const SECOND: Duration = Duration::from_secs(1);

fn start() -> Instant {
    Instant::now()
}

#[test]
fn a_new_tween_rests_at_its_value() {
    let mut tween = Tween::new(0.25);
    assert_eq!(tween.current(), 0.25);
    assert_eq!(tween.sample(start()), 0.25);
    assert!(!tween.is_running());
}

#[test]
fn a_retargeted_tween_is_at_its_ends_at_the_start_and_the_end() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    assert_eq!(tween.sample(t0), 0.0, "the first sample is the start value");
    assert_eq!(tween.sample(t0 + SECOND), 1.0);
    assert!(!tween.is_running(), "the tween settled at its target");
    assert_eq!(tween.sample(t0 + SECOND * 5), 1.0);
}

#[test]
fn the_curve_eases_out() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    tween.sample(t0);
    let half = tween.sample(t0 + SECOND / 2);
    assert!(
        half > 0.5,
        "an ease-out is past the middle at half time: {half}"
    );
    assert!(half < 1.0);
}

#[test]
fn the_clock_starts_at_the_first_sample() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    // The first sample comes late, as when a window took time to build.
    let late = t0 + SECOND * 3;
    assert_eq!(tween.sample(late), 0.0);
    assert!(
        tween.is_running(),
        "the late first sample did not use up the duration"
    );
    assert_eq!(tween.sample(late + SECOND), 1.0);
}

#[test]
fn a_retarget_midway_continues_from_the_current_value() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    tween.sample(t0);
    let midway = tween.sample(t0 + SECOND / 2);
    tween.retarget(0.0, SECOND);
    assert_eq!(tween.current(), midway, "retargeting does not jump");
    let t1 = t0 + SECOND / 2;
    assert_eq!(tween.sample(t1), midway);
    assert_eq!(tween.sample(t1 + SECOND), 0.0);
}

#[test]
fn a_move_after_the_next_frame_starts_its_clock_one_sample_later() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget_after_next_frame(1.0, SECOND);
    assert_eq!(tween.sample(t0), 0.0, "the first sample only waits");
    // The display delivers its first frame late.
    let frame = t0 + SECOND * 4;
    assert_eq!(tween.sample(frame), 0.0, "the clock starts here");
    assert!(tween.is_running());
    assert_eq!(tween.sample(frame + SECOND), 1.0);
}

#[test]
fn a_zero_duration_move_after_the_next_frame_still_jumps() {
    let mut tween = Tween::new(0.0);
    tween.retarget_after_next_frame(1.0, Duration::ZERO);
    assert_eq!(tween.current(), 1.0);
    assert!(!tween.is_running());
}

#[test]
fn a_zero_duration_jumps() {
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, Duration::ZERO);
    assert_eq!(tween.current(), 1.0);
    assert!(!tween.is_running());
}

#[test]
fn asking_for_the_current_target_does_not_restart_the_move() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    tween.sample(t0);
    let midway = tween.sample(t0 + SECOND / 2);
    tween.retarget(1.0, SECOND);
    assert_eq!(tween.sample(t0 + SECOND / 2), midway);
    assert_eq!(tween.sample(t0 + SECOND), 1.0);
}

#[test]
fn reading_the_current_value_does_not_start_the_clock() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget(1.0, SECOND);
    assert_eq!(tween.current(), 0.0);
    assert_eq!(tween.current(), 0.0);
    assert_eq!(
        tween.sample(t0 + SECOND * 10),
        0.0,
        "the first sample still starts the clock"
    );
}

// =========================================================
// Curves
// =========================================================

/// The overshooting curve of the emblem's lift (CSS
/// `cubic-bezier(0.34, 1.56, 0.64, 1)`).
const OVERSHOOT: Curve = Curve::CubicBezier(0.34, 1.56, 0.64, 1.0);

#[test]
fn a_bezier_curve_starts_at_zero_and_ends_at_one() {
    assert_eq!(OVERSHOOT.at(0.0), 0.0);
    assert_eq!(OVERSHOOT.at(1.0), 1.0);
    assert_eq!(OVERSHOOT.at(-1.0), 0.0, "progress is clamped");
    assert_eq!(OVERSHOOT.at(2.0), 1.0, "progress is clamped");
}

#[test]
fn the_overshoot_curve_passes_its_target_by_under_ten_percent() {
    let middle = OVERSHOOT.at(0.5);
    assert!(middle > 1.08 && middle < 1.10, "{middle}");
    let peak = (0..=1000)
        .map(|step| OVERSHOOT.at(step as f32 / 1000.0))
        .fold(f32::MIN, f32::max);
    assert!(peak > 1.05 && peak < 1.10, "{peak}");
}

#[test]
fn a_bezier_curve_with_a_straight_diagonal_is_linear() {
    let linear = Curve::CubicBezier(0.25, 0.25, 0.75, 0.75);
    for step in 0..=10 {
        let progress = step as f32 / 10.0;
        assert!((linear.at(progress) - progress).abs() < 1e-3, "{progress}");
    }
}

#[test]
fn css_ease_out_is_fast_at_the_start_and_settles() {
    let ease_out = Curve::CubicBezier(0.0, 0.0, 0.58, 1.0);
    assert!(ease_out.at(0.25) > 0.3, "{}", ease_out.at(0.25));
    assert!(ease_out.at(0.99) < 1.0);
}

#[test]
fn the_ease_out_curve_is_the_default_of_retarget() {
    let t0 = start();
    let mut plain = Tween::new(0.0);
    plain.retarget(1.0, SECOND);
    let mut explicit = Tween::new(0.0);
    explicit.retarget_with(1.0, SECOND, Curve::EaseOut);
    plain.sample(t0);
    explicit.sample(t0);
    assert_eq!(
        plain.sample(t0 + SECOND / 3),
        explicit.sample(t0 + SECOND / 3)
    );
    assert_eq!(plain.sample(t0 + SECOND / 3), ease(1.0 / 3.0) * 1.0);
}

#[test]
fn a_tween_follows_the_curve_it_was_given_and_ends_on_its_target() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget_with(1.0, SECOND, OVERSHOOT);
    tween.sample(t0);
    let middle = tween.sample(t0 + SECOND / 2);
    assert!(middle > 1.0, "the tween overshoots: {middle}");
    assert_eq!(tween.sample(t0 + SECOND), 1.0);
    assert!(!tween.is_running());
}

#[test]
fn a_curved_retarget_midway_starts_from_the_current_value() {
    let t0 = start();
    let mut tween = Tween::new(0.0);
    tween.retarget_with(1.0, SECOND, OVERSHOOT);
    tween.sample(t0);
    let midway = tween.sample(t0 + SECOND / 2);
    tween.retarget_with(0.0, SECOND, Curve::EaseOut);
    assert_eq!(tween.current(), midway);
    assert_eq!(tween.sample(t0 + SECOND / 2), midway);
    assert_eq!(tween.sample(t0 + SECOND / 2 + SECOND), 0.0);
}

#[test]
fn a_zero_duration_curved_retarget_jumps() {
    let mut tween = Tween::new(0.0);
    tween.retarget_with(1.0, Duration::ZERO, OVERSHOOT);
    assert_eq!(tween.current(), 1.0);
    assert!(!tween.is_running());
}

#[test]
fn a_move_that_waits_rests_first_and_then_takes_its_whole_duration() {
    let start = Instant::now();
    let mut tween = Tween::new(1.0);
    tween.retarget_after(SECOND, 0.0, SECOND);
    assert_eq!(tween.target(), 0.0);
    assert_eq!(tween.sample(start), 1.0);
    assert_eq!(tween.sample(start + SECOND), 1.0);
    assert!(tween.is_running());
    // Asking again neither restarts nor shortens it.
    tween.retarget_after(Duration::ZERO, 0.0, SECOND);
    assert_eq!(tween.sample(start + SECOND), 1.0);
    let middle = tween.sample(start + SECOND * 3 / 2);
    assert!(middle > 0.0 && middle < 1.0);
    assert_eq!(tween.sample(start + SECOND * 2), 0.0);
    assert!(!tween.is_running());
    // The wait belongs to that move only.
    tween.retarget(1.0, SECOND);
    tween.sample(start + SECOND * 3);
    assert_eq!(tween.sample(start + SECOND * 4), 1.0);
}
