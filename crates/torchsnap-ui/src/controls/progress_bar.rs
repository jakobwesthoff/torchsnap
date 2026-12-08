// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ProgressBar`: a determinate fill, or a pulsing or sliding bar for
//! work of unknown length.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, ease_in_out,
    pulsating_between, px, relative,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Theme};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Progress {
    /// Share of the work done, 0 to 1.
    Fraction(f32),
    Pulsing,
    Sliding,
}

/// `fraction` limited to 0 to 1. A fraction that is not a number counts
/// as no progress.
pub fn clamp_fraction(fraction: f32) -> f32 {
    if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    }
}

#[derive(IntoElement)]
pub struct ProgressBar {
    id: ElementId,
    progress: Progress,
    slim: bool,
    accessible: Accessible,
}

impl ProgressBar {
    pub const HEIGHT: f32 = 6.0;

    /// The height of a [`slim`](Self::slim) bar.
    pub const SLIM_HEIGHT: f32 = 2.0;

    /// A bar at no progress. It shows no text, so `aria_label` names what
    /// is in progress.
    pub fn new(id: impl Into<ElementId>, aria_label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            progress: Progress::Fraction(0.0),
            slim: false,
            accessible: Accessible::labelled(Role::ProgressIndicator, aria_label),
        }
    }

    /// Fills the bar to `fraction` (0 to 1).
    #[must_use]
    pub fn fraction(mut self, fraction: f32) -> Self {
        self.progress = Progress::Fraction(clamp_fraction(fraction));
        self
    }

    /// Shows work whose length is unknown.
    #[must_use]
    pub fn pulsing(mut self) -> Self {
        self.progress = Progress::Pulsing;
        self
    }

    /// Shows work whose length is unknown as a short segment that runs
    /// across the track and starts again from the left.
    #[must_use]
    pub fn sliding(mut self) -> Self {
        self.progress = Progress::Sliding;
        self
    }

    /// Draws the bar [`SLIM_HEIGHT`](Self::SLIM_HEIGHT) high, for a bar
    /// that runs along an edge, such as the launcher's busy bar below the
    /// search field.
    #[must_use]
    pub fn slim(mut self) -> Self {
        self.slim = true;
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        let fill = div()
            .h_full()
            .rounded_full()
            .bg(palette.accent)
            .debug_selector(|| "progress-fill".into());
        let height = if self.slim {
            Self::SLIM_HEIGHT
        } else {
            Self::HEIGHT
        };
        let track = div()
            .id(self.id.clone())
            .w_full()
            .h(px(height))
            .rounded_full()
            .overflow_hidden()
            .relative()
            .bg(palette.track);
        let track = match self.progress {
            Progress::Fraction(fraction) => track
                .aria_numeric_value(f64::from(fraction) * 100.0)
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(100.0)
                .child(fill.w(relative(fraction))),
            // With Reduce Motion on, the bar of unknown length is a full,
            // still bar: the pulse is the only thing that says "working".
            // A segment that stands still says nothing, so Reduce Motion
            // shows the same full bar as for a pulse.
            Progress::Sliding if Theme::of(cx).reduce_motion => track.child(fill.w_full()),
            Progress::Sliding => track.child(
                fill.absolute()
                    .top_0()
                    .w(relative(SLIDE_SEGMENT))
                    .with_animation(
                        (self.id, "slide"),
                        Animation::new(SLIDE_PERIOD)
                            .repeat_synced()
                            .with_easing(ease_in_out),
                        |segment, progress| segment.left(relative(slide_offset(progress))),
                    ),
            ),
            Progress::Pulsing if Theme::of(cx).reduce_motion => track.child(fill.w_full()),
            Progress::Pulsing => track.child(
                fill.w_full().with_animation(
                    (self.id, "pulse"),
                    // Phase-locked to the app's clock: a test controls that
                    // clock, and every bar on screen pulses in step.
                    Animation::new(PULSE_PERIOD)
                        .repeat_synced()
                        .with_easing(pulsating_between(0.35, 1.0)),
                    |fill, opacity| fill.opacity(opacity),
                ),
            ),
        };
        self.accessible.apply(track)
    }
}

/// One full dim-and-brighten of a pulsing bar, and one cycle of an
/// `animate` pulse or slide.
pub(crate) const PULSE_PERIOD: Duration = Duration::from_millis(1400);

/// One run of the sliding segment from the left edge to the right one.
pub(crate) const SLIDE_PERIOD: Duration = Duration::from_millis(1200);

/// The share of the track the sliding segment is wide.
pub(crate) const SLIDE_SEGMENT: f32 = 0.3;

/// Where the left edge of the sliding segment stands at `progress` of a
/// run, as a share of the track: from one segment width left of the track,
/// so the segment enters from outside, to the right edge, so it leaves
/// the same way.
pub(crate) fn slide_offset(progress: f32) -> f32 {
    -SLIDE_SEGMENT + (1.0 + SLIDE_SEGMENT) * progress
}

#[cfg(test)]
#[path = "progress_bar_tests.rs"]
mod tests;
