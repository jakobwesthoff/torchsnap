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

/// Opens a window with a sliding bar, with Reduce Motion as given.
fn open_sliding(cx: &mut TestAppContext, reduce_motion: bool) -> &mut VisualTestContext {
    cx.update(|cx| {
        Theme::force(WindowAppearance::Light, cx);
        Theme::set_reduce_motion(reduce_motion, cx);
    });
    probe(cx, || {
        ProgressBar::new("s", "Download")
            .sliding()
            .into_any_element()
    })
    .1
}

/// Where the sliding segment's left edge and width stand in the last
/// frame, as shares of the track's width.
fn segment_share(cx: &mut VisualTestContext) -> (f32, f32) {
    let track = cx.debug_bounds("probe").expect("laid out");
    let segment = cx
        .debug_bounds("progress-fill")
        .expect("the segment is drawn");
    let width = f32::from(track.size.width);
    (
        f32::from(segment.origin.x - track.origin.x) / width,
        f32::from(segment.size.width) / width,
    )
}

#[gpui::test]
fn a_sliding_segment_is_a_share_of_the_track_that_moves_right_with_the_app_clock(
    cx: &mut TestAppContext,
) {
    let cx = open_sliding(cx, false);
    let (start, width) = segment_share(cx);
    assert!((width - SLIDE_SEGMENT).abs() < 1e-3, "{width}");
    assert!(start < 0.0, "the segment enters from outside: {start}");
    cx.executor().advance_clock(SLIDE_PERIOD / 2);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (middle, _) = segment_share(cx);
    assert!(
        (middle - (1.0 - SLIDE_SEGMENT) / 2.0).abs() < 1e-3,
        "half a run later the segment is centred: {middle}"
    );
}

#[gpui::test]
fn a_sliding_bar_starts_again_after_a_run(cx: &mut TestAppContext) {
    let cx = open_sliding(cx, false);
    let (start, _) = segment_share(cx);
    cx.executor().advance_clock(SLIDE_PERIOD);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!((segment_share(cx).0 - start).abs() < 1e-3);
}

#[gpui::test]
fn a_sliding_bar_holds_still_as_a_full_bar_when_motion_is_reduced(cx: &mut TestAppContext) {
    let cx = open_sliding(cx, true);
    assert_eq!(segment_share(cx), (0.0, 1.0));
}

#[test]
fn the_segment_runs_from_outside_the_left_edge_to_the_right_edge() {
    assert_eq!(slide_offset(0.0), -SLIDE_SEGMENT);
    assert!((slide_offset(1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn a_sliding_bar_has_the_progress_role_and_its_label() {
    assert_eq!(
        ProgressBar::new("s", "Download").sliding().accessible(),
        &Accessible::labelled(Role::ProgressIndicator, "Download")
    );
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
    for mode in 0..3 {
        let height = laid_out_height(cx, move || {
            let bar = ProgressBar::new("p", "Download").fraction(0.5);
            match mode {
                0 => bar,
                1 => bar.pulsing(),
                _ => bar.sliding(),
            }
            .into_any_element()
        });
        assert_eq!(height, ProgressBar::HEIGHT);
    }
}

#[gpui::test]
fn a_slim_bar_takes_the_slim_height_in_every_mode(cx: &mut TestAppContext) {
    for mode in 0..3 {
        let height = laid_out_height(cx, move || {
            let bar = ProgressBar::new("p", "Download").fraction(0.5).slim();
            match mode {
                0 => bar,
                1 => bar.pulsing(),
                _ => bar.sliding(),
            }
            .into_any_element()
        });
        assert_eq!(height, ProgressBar::SLIM_HEIGHT);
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
