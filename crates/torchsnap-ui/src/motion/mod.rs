// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Short eased transitions: [`Tween`], the value that moves, and
//! [`window_fade`], which fades a transparent, borderless window in and out
//! with it.
//!
//! The fade is root opacity, so it fits windows that draw on a
//! transparent background. A titled window would fade its
//! content against an opaque background while the title bar stays drawn.
//! Opacity multiplies into every primitive's colour instead of
//! compositing the window as a group, so overlapping shapes show through
//! each other while it runs.

use std::time::{Duration, Instant};

use gpui::App;

use crate::theme::Theme;

mod window;

#[cfg(any(test, feature = "test-support"))]
pub use window::hold_alpha;
pub use window::{fade_in, fade_out, fading_out, hidden, window_fade};

/// The curve of every transition: `1 - (1 - t)^EASE_EXPONENT`, fast at
/// the start and settling at the end.
pub const EASE_EXPONENT: i32 = 3;

/// The ease-out curve at `progress`, 0 to 1.
pub fn ease(progress: f32) -> f32 {
    1.0 - (1.0 - progress.clamp(0.0, 1.0)).powi(EASE_EXPONENT)
}

/// The shape of a move: how far along the way the value is at a share
/// of the time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// [`ease`].
    EaseOut,
    /// CSS `cubic-bezier(x1, y1, x2, y2)`. A `y` above 1 overshoots the
    /// target before settling on it.
    CubicBezier(f32, f32, f32, f32),
}

impl Curve {
    /// The curve's value at `progress`, 0 to 1. It is 0 at the start and 1
    /// at the end, and for a bezier curve it may pass 1 in between.
    pub fn at(self, progress: f32) -> f32 {
        let progress = progress.clamp(0.0, 1.0);
        // The ends are exact: the bisection below only gets near them.
        if progress == 0.0 || progress == 1.0 {
            return progress;
        }
        match self {
            Self::EaseOut => ease(progress),
            Self::CubicBezier(x1, y1, x2, y2) => {
                // A bezier curve is given by a parameter `t`, and the
                // time is its x coordinate, so `t` is looked up for
                // the time first. x grows with `t` whenever the control
                // points' x lie in 0..=1, which CSS requires, so bisection
                // finds it.
                let (mut low, mut high) = (0.0_f32, 1.0_f32);
                for _ in 0..24 {
                    let middle = (low + high) / 2.0;
                    if bezier(middle, x1, x2) < progress {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                bezier((low + high) / 2.0, y1, y2)
            }
        }
    }
}

/// One coordinate of a cubic bezier curve from 0 to 1 whose control points
/// have the coordinates `c1` and `c2`, at parameter `t`.
fn bezier(t: f32, c1: f32, c2: f32) -> f32 {
    let inverse = 1.0 - t;
    3.0 * inverse * inverse * t * c1 + 3.0 * inverse * t * t * c2 + t * t * t
}

/// `base`, or nothing under the system's Reduce motion setting. Transitions
/// read the setting here. An animation that a duration does not cover, such
/// as the scrollbar's fade, reads `Theme::reduce_motion` itself.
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
    curve: Curve,
    /// How long the value rests before it moves.
    wait: Duration,
    /// When the wait before the move began. `None` until the first [`Tween::sample`] after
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
            curve: Curve::EaseOut,
            wait: Duration::ZERO,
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
        self.retarget_with(to, duration, Curve::EaseOut);
    }

    /// Like [`Tween::retarget`], with the move following `curve`.
    pub fn retarget_with(&mut self, to: f32, duration: Duration, curve: Curve) {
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
        self.curve = curve;
        self.wait = Duration::ZERO;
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

    /// Like [`Tween::retarget`], but the value rests for `wait` first.
    pub fn retarget_after(&mut self, wait: Duration, to: f32, duration: Duration) {
        if to != self.to {
            self.retarget(to, duration);
            self.wait = wait;
        }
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
        let moved = now
            .saturating_duration_since(since)
            .saturating_sub(self.wait);
        let progress = moved.as_secs_f32() / self.duration.as_secs_f32();
        self.last = self.from + (self.to - self.from) * self.curve.at(progress);
        if progress >= 1.0 {
            self.from = self.to;
            self.last = self.to;
            self.running = false;
        }
        self.last
    }
}

#[cfg(test)]
mod tests;
