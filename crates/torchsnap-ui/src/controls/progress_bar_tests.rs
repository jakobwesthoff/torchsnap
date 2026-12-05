// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use gpui::{TestAppContext, VisualTestContext};

use super::*;
use crate::test_support::{laid_out_height, probe};
use crate::theme::Theme;
use gpui::WindowAppearance;

/// The opacity the fill in the accent colour is painted at in the
/// window's last frame.
fn fill_alpha(cx: &mut VisualTestContext, accent: gpui::Hsla) -> f32 {
    cx.update(|window, _| {
        crate::test_support::quads::painted_quads(window)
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

/// The visual tests compare a story's pixels with a tracked reference,
/// so the pulse follows the app's clock, which a test controls, and not
/// the wall clock, which differs between two runs.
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
fn the_track_is_drawn_in_the_track_colour_in_both_appearances(cx: &mut TestAppContext) {
    for appearance in [WindowAppearance::Light, WindowAppearance::Dark] {
        let expected = cx.update(|cx| {
            Theme::force(appearance, cx);
            theme::palette(cx).track
        });
        let (_, cx) = probe(cx, || {
            ProgressBar::new("p", "Download")
                .fraction(0.5)
                .into_any_element()
        });
        assert!(paints(cx, expected), "{appearance:?}");
    }
}
