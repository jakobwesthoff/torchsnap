// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Short eased transitions: [`Tween`], the value that moves, and
//! [`window_fade`], which fades a transparent, borderless window in and out
//! with it.
//!
//! The fade is root opacity, so it fits windows like the launcher that
//! draw on a transparent background. A titled window would fade its
//! content against an opaque background while the title bar stays drawn.
//! Opacity multiplies into every primitive's colour instead of
//! compositing the window as a group, so overlapping shapes show through
//! each other while it runs.

use std::time::{Duration, Instant};

use gpui::App;

use crate::theme::Theme;

mod window;

#[cfg(any(test, feature = "test-support"))]
pub use window::{current_alpha, hold_alpha};
pub use window::{fade_in, fade_out, hidden, window_fade};

/// The curve of every transition: `1 - (1 - t)^EASE_EXPONENT`, fast at
/// the start and settling at the end.
pub const EASE_EXPONENT: i32 = 3;

/// The ease-out curve at `progress`, 0 to 1.
pub fn ease(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(EASE_EXPONENT)
}

/// `base`, or nothing under the system's Reduce motion setting. The one
/// place the setting is read for transitions.
pub fn duration(base: Duration, cx: &App) -> Duration {
    if Theme::of(cx).reduce_motion {
        Duration::ZERO
    } else {
        base
    }
}

/// A value that eases from where it is to a target.
#[derive(Debug, Clone, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    duration: Duration,
    /// When the move began. `None` until the first [`Tween::sample`] after
    /// a retarget, so the time spent creating a window does not eat into
    /// the move.
    since: Option<Instant>,
    running: bool,
    /// The next sample only waits: see [`Tween::retarget_after_next_frame`].
    skip_sample: bool,
    last: f32,
}

impl Tween {
    /// A tween resting at `value`.
    pub fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            duration: Duration::ZERO,
            since: None,
            running: false,
            skip_sample: false,
            last: value,
        }
    }

    /// The value at the last sample, or the start value before the first.
    /// Reading it changes nothing.
    pub fn current(&self) -> f32 {
        self.last
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Moves toward `to` over `duration`, starting from the current value.
    /// A zero duration jumps. Asking for the target the tween is already
    /// heading to changes nothing, so a repeated request does not restart
    /// the move.
    pub fn retarget(&mut self, to: f32, duration: Duration) {
        if to == self.to {
            return;
        }
        if duration.is_zero() {
            *self = Self::new(to);
            return;
        }
        self.from = self.last;
        self.to = to;
        self.duration = duration;
        self.since = None;
        self.running = true;
        self.skip_sample = false;
    }

    /// Like [`Tween::retarget`], but the clock starts one sample later than
    /// it otherwise would. For a window that was just shown: the sample
    /// that follows the retarget is drawn at once, while the window is not
    /// on screen yet, and the frames that people see come only when the
    /// display delivers them.
    pub fn retarget_after_next_frame(&mut self, to: f32, duration: Duration) {
        self.retarget(to, duration);
        self.skip_sample = self.running;
    }

    /// The value at `now`. The first sample after a retarget starts the
    /// clock.
    pub fn sample(&mut self, now: Instant) -> f32 {
        if !self.running {
            return self.last;
        }
        if std::mem::take(&mut self.skip_sample) {
            return self.last;
        }
        let since = *self.since.get_or_insert(now);
        let progress =
            now.saturating_duration_since(since).as_secs_f32() / self.duration.as_secs_f32();
        self.last = self.from + (self.to - self.from) * ease(progress);
        if progress >= 1.0 {
            self.from = self.to;
            self.last = self.to;
            self.running = false;
        }
        self.last
    }
}

#[cfg(test)]
mod tests {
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
}
