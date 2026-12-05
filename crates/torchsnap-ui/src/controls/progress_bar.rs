// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `ProgressBar`: a determinate fill, or a pulsing bar for work of
//! unknown length.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, App, ElementId, InteractiveElement, IntoElement, ParentElement,
    RenderOnce, SharedString, StatefulInteractiveElement, Styled, Window, div, pulsating_between,
    px, relative,
};

use crate::a11y::{Accessible, Role};
use crate::theme::{self, Theme};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Progress {
    /// Share of the work done, 0 to 1.
    Fraction(f32),
    Pulsing,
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
    accessible: Accessible,
}

impl ProgressBar {
    pub const HEIGHT: f32 = 6.0;

    /// A bar at no progress. It shows no text, so `aria_label` names what
    /// is in progress.
    pub fn new(id: impl Into<ElementId>, aria_label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            progress: Progress::Fraction(0.0),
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
        let track = div()
            .id(self.id.clone())
            .w_full()
            .h(px(Self::HEIGHT))
            .rounded_full()
            .overflow_hidden()
            .bg(palette.surface_active);
        let track = match self.progress {
            Progress::Fraction(fraction) => track
                .aria_numeric_value(f64::from(fraction) * 100.0)
                .aria_min_numeric_value(0.0)
                .aria_max_numeric_value(100.0)
                .child(fill.w(relative(fraction))),
            // With Reduce Motion on, the bar of unknown length is a full,
            // still bar: the pulse is the only thing that says "working".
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

/// One full dim-and-brighten of a pulsing bar.
const PULSE_PERIOD: Duration = Duration::from_millis(1400);

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;
    use crate::test_support::{laid_out_height, probe};
    use crate::theme::Theme;
    use gpui::WindowAppearance;

    /// The opacity the fill in the accent colour is painted at in the
    /// window's last frame.
    fn fill_alpha(cx: &mut VisualTestContext, accent: gpui::Hsla) -> f32 {
        cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .filter_map(|quad| quad.background.as_solid())
                .find(|colour| colour.h == accent.h && colour.s == accent.s)
                .map(|colour| colour.a)
                .expect("the fill is painted in the accent colour")
        })
    }

    /// Opens a window with a pulsing bar and returns the accent colour.
    fn open_pulsing(
        cx: &mut TestAppContext,
        reduce_motion: bool,
    ) -> (gpui::Hsla, &mut VisualTestContext) {
        let accent = cx.update(|cx| {
            Theme::force(WindowAppearance::Light, cx);
            Theme::set_reduce_motion(reduce_motion, cx);
            theme::palette(cx).accent
        });
        let (_, cx) = probe(cx, || {
            ProgressBar::new("p", "Download")
                .pulsing()
                .into_any_element()
        });
        (accent, cx)
    }

    /// The opacity the fill of a pulsing bar is painted at, with Reduce
    /// Motion as given.
    fn pulsing_fill_alpha(cx: &mut TestAppContext, reduce_motion: bool) -> f32 {
        let (accent, cx) = open_pulsing(cx, reduce_motion);
        fill_alpha(cx, accent)
    }

    /// The visual tests render a story twice and compare the pixels, so
    /// the pulse follows the app's clock, which a test controls, and not
    /// the wall clock, which differs between two renderings.
    #[gpui::test]
    fn the_pulse_does_not_move_with_wall_clock_time(cx: &mut TestAppContext) {
        let (accent, cx) = open_pulsing(cx, false);
        let first = fill_alpha(cx, accent);
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(150) {
            std::hint::spin_loop();
        }
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert_eq!(fill_alpha(cx, accent), first);
    }

    #[gpui::test]
    fn the_pulse_moves_with_the_app_clock(cx: &mut TestAppContext) {
        let (accent, cx) = open_pulsing(cx, false);
        let first = fill_alpha(cx, accent);
        cx.executor().advance_clock(PULSE_PERIOD / 4);
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        assert!(
            fill_alpha(cx, accent) > first,
            "a quarter period after the start the fill is brighter than at the start"
        );
    }

    #[gpui::test]
    fn a_pulsing_bar_dims_and_brightens_when_motion_is_allowed(cx: &mut TestAppContext) {
        let alpha = pulsing_fill_alpha(cx, false);
        assert!(alpha < 1.0, "the pulse starts below full opacity: {alpha}");
    }

    #[gpui::test]
    fn a_pulsing_bar_holds_still_at_full_opacity_when_motion_is_reduced(cx: &mut TestAppContext) {
        assert_eq!(pulsing_fill_alpha(cx, true), 1.0);
    }

    #[test]
    fn a_fraction_is_limited_to_the_range_of_the_bar() {
        let table = [
            (-1.0, 0.0),
            (0.0, 0.0),
            (0.25, 0.25),
            (1.0, 1.0),
            (7.0, 1.0),
            (f32::NAN, 0.0),
            (f32::INFINITY, 1.0),
            (f32::NEG_INFINITY, 0.0),
        ];
        for (given, expected) in table {
            assert_eq!(clamp_fraction(given), expected, "{given}");
        }
    }

    #[gpui::test]
    fn the_bar_takes_its_fixed_height(cx: &mut TestAppContext) {
        for pulsing in [false, true] {
            let height = laid_out_height(cx, move || {
                let bar = ProgressBar::new("p", "Download").fraction(0.5);
                if pulsing { bar.pulsing() } else { bar }.into_any_element()
            });
            assert_eq!(height, ProgressBar::HEIGHT);
        }
    }

    #[gpui::test]
    fn the_fill_is_the_given_share_of_the_track(cx: &mut TestAppContext) {
        for (fraction, share) in [(0.0, 0.0), (0.25, 0.25), (1.0, 1.0), (3.0, 1.0)] {
            let (_, cx) = probe(cx, move || {
                ProgressBar::new("p", "Download")
                    .fraction(fraction)
                    .into_any_element()
            });
            let track = cx.debug_bounds("probe").expect("laid out").size.width;
            let fill = cx.debug_bounds("progress-fill").expect("the fill is drawn");
            assert_eq!(f32::from(fill.size.width), f32::from(track) * share);
        }
    }

    #[gpui::test]
    fn a_pulsing_bar_fills_the_whole_track(cx: &mut TestAppContext) {
        let (_, cx) = probe(cx, || {
            ProgressBar::new("p", "Download")
                .pulsing()
                .into_any_element()
        });
        let track = cx.debug_bounds("probe").expect("laid out").size.width;
        let fill = cx.debug_bounds("progress-fill").expect("the fill is drawn");
        assert_eq!(fill.size.width, track);
    }

    #[test]
    fn the_bar_has_the_progress_role_and_its_label() {
        assert_eq!(
            ProgressBar::new("p", "Download").accessible(),
            &Accessible::labelled(Role::ProgressIndicator, "Download")
        );
    }
}
