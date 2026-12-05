// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

const fn m(content: f32, viewport: f32, offset: f32) -> Metrics {
    Metrics {
        content,
        viewport,
        offset,
    }
}

#[test]
fn thumb_table() {
    // (metrics, track, expected top and len; None when it fits)
    let cases = [
        (m(100., 100., 0.), 100., None),
        (m(50., 100., 0.), 100., None),
        (m(200., 100., 0.), 100., Some((0., 50.))),
        (m(200., 100., 50.), 100., Some((25., 50.))),
        (m(200., 100., 100.), 100., Some((50., 50.))),
        // An offset past the end (a list that shrank) stays inside the track.
        (m(200., 100., 400.), 100., Some((50., 50.))),
        // A negative offset (rubber band) clamps to the start.
        (m(200., 100., -30.), 100., Some((0., 50.))),
        // A very long list keeps a grabbable thumb.
        (m(100_000., 100., 0.), 100., Some((0., MIN_THUMB_LEN))),
        // A track shorter than the minimum thumb fills the track.
        (m(1000., 10., 0.), 10., Some((0., 10.))),
    ];
    for (metrics, track, expected) in cases {
        let got = thumb(metrics, track).map(|t| (t.top, t.len));
        assert_eq!(got, expected, "{metrics:?} in a track of {track}");
    }
}

#[test]
fn max_offset_never_goes_negative() {
    assert_eq!(m(50., 100., 0.).max_offset(), 0.);
    assert_eq!(m(300., 100., 0.).max_offset(), 200.);
    assert!(!m(100., 100., 0.).is_scrollable());
    assert!(m(101., 100., 0.).is_scrollable());
}

#[test]
fn thumb_position_and_offset_round_trip() {
    let metrics = m(1000., 100., 0.);
    for offset in [0., 1., 123.4, 450., 899., 900.] {
        let metrics = Metrics { offset, ..metrics };
        let t = thumb(metrics, 100.).expect("content overflows");
        let back = offset_for_thumb_top(metrics, 100., t.top);
        assert!((back - offset).abs() < 1e-3, "{offset} came back as {back}");
    }
}

#[test]
fn thumb_top_beyond_the_track_clamps() {
    let metrics = m(200., 100., 0.);
    assert_eq!(offset_for_thumb_top(metrics, 100., -20.), 0.);
    assert_eq!(offset_for_thumb_top(metrics, 100., 500.), 100.);
}

#[test]
fn no_travel_means_offset_zero() {
    // Content that fits has no thumb travel; dividing by it must not
    // produce NaN.
    let metrics = m(80., 100., 0.);
    assert_eq!(offset_for_thumb_top(metrics, 100., 10.), 0.);
    assert_eq!(offset_for_track_click(metrics, 100., 10.), 0.);
    assert_eq!(offset_for_drag(metrics, 100., 10., 0.), 0.);
}

#[test]
fn a_track_click_centres_the_thumb() {
    let metrics = m(200., 100., 0.);
    // Thumb is 50 long, travel 50, max offset 100: click at 50 puts the
    // thumb top at 25, which is half way.
    assert_eq!(offset_for_track_click(metrics, 100., 50.), 50.);
    assert_eq!(offset_for_track_click(metrics, 100., 0.), 0.);
    assert_eq!(offset_for_track_click(metrics, 100., 100.), 100.);
}

#[test]
fn a_drag_keeps_the_grab_point_under_the_pointer() {
    let metrics = m(200., 100., 0.);
    // Grabbed 10 below the top: pointer at 35 means a thumb top of 25.
    assert_eq!(offset_for_drag(metrics, 100., 35., 10.), 50.);
    assert_eq!(offset_for_drag(metrics, 100., 5., 10.), 0.);
}

#[test]
fn reduced_motion_hides_the_thumb_at_once() {
    let ms = Duration::from_millis;
    let cases = [
        // (since activity, engaged, expected)
        (ms(0), false, 1.0),
        (ms(899), false, 1.0),
        (ms(900), false, 0.0),
        (ms(900 + 125), false, 0.0),
        (ms(60_000), false, 0.0),
        (ms(60_000), true, 1.0),
    ];
    for (since, engaged, expected) in cases {
        assert_eq!(
            thumb_opacity(true, true, since, engaged),
            expected,
            "{since:?}, engaged {engaged}"
        );
    }
    // A system that never hides its scrollbars keeps them.
    assert_eq!(thumb_opacity(false, true, ms(60_000), false), 1.0);
}

#[test]
fn opacity_table() {
    let ms = Duration::from_millis;
    let cases = [
        // (auto_hide, since activity, engaged, expected)
        (false, ms(10_000), false, 1.0),
        (true, ms(0), false, 1.0),
        (true, ms(899), false, 1.0),
        (true, ms(900 + 125), false, 0.5),
        (true, ms(900 + 250), false, 0.0),
        (true, ms(60_000), false, 0.0),
        (true, ms(60_000), true, 1.0),
    ];
    for (auto_hide, since, engaged, expected) in cases {
        let got = thumb_opacity(auto_hide, false, since, engaged);
        assert!(
            (got - expected).abs() < 1e-3,
            "auto_hide {auto_hide}, {since:?}, engaged {engaged}: {got}"
        );
    }
}

// =========================================================
// What shows the bar
// =========================================================

/// The thumb's opacity at the time `at`, on a system that hides idle
/// scrollbars when `system_hides`.
fn opacity(state: &ScrollbarState, at: Instant, system_hides: bool) -> f32 {
    thumb_opacity(
        system_hides,
        false,
        state.since_activity(at).unwrap_or(Duration::MAX),
        state.engaged(),
    )
}

#[test]
fn a_bar_the_pointer_never_reached_is_hidden() {
    let state = ScrollbarState::default();
    assert_eq!(opacity(&state, Instant::now(), true), 0.0);
}

#[test]
fn the_pointer_in_the_edge_strip_shows_the_bar() {
    let start = Instant::now();
    let mut state = ScrollbarState::default();
    state.hover(true, start);
    assert_eq!(opacity(&state, start + Duration::from_secs(60), true), 1.0);
}

#[test]
fn the_bar_fades_once_the_pointer_has_left() {
    let start = Instant::now();
    let mut state = ScrollbarState::default();
    state.hover(true, start);
    let left = start + Duration::from_secs(60);
    state.hover(false, left);
    assert_eq!(opacity(&state, left, true), 1.0, "it stays a moment");
    let halfway = left + FADE_DELAY + FADE_DURATION / 2;
    assert!((opacity(&state, halfway, true) - 0.5).abs() < 1e-3);
    let gone = left + FADE_DELAY + FADE_DURATION;
    assert_eq!(opacity(&state, gone, true), 0.0);
}

#[test]
fn the_bar_fades_after_a_drag_that_ended_outside_the_strip() {
    let start = Instant::now();
    let mut state = ScrollbarState::default();
    state.hover(true, start);
    state.grab = Some(4.0);
    // The pointer leaves the narrow strip as soon as the drag moves.
    state.hover(false, start);
    let released = start + Duration::from_secs(10);
    state.release(released);
    assert_eq!(opacity(&state, released, true), 1.0);
    let gone = released + FADE_DELAY + FADE_DURATION;
    assert_eq!(opacity(&state, gone, true), 0.0);
}

#[test]
fn a_system_that_shows_scrollbars_keeps_the_bar_shown() {
    let state = ScrollbarState::default();
    assert_eq!(opacity(&state, Instant::now(), false), 1.0);
}

#[test]
fn only_a_horizontal_bar_that_is_shown_and_scrolls_takes_a_strip() {
    // (system hides, bar always visible, axis, metrics, takes a strip)
    let scrolls = m(200., 100., 0.);
    let fits = m(100., 100., 0.);
    let (h, v) = (Axis::Horizontal, Axis::Vertical);
    let cases = [
        (false, false, h, scrolls, true),
        (false, false, h, fits, false),
        (true, false, h, scrolls, false),
        (true, false, h, fits, false),
        (true, true, h, scrolls, true),
        (true, true, h, fits, false),
        (false, true, h, scrolls, true),
        (false, true, h, fits, false),
        // A vertical bar stays over the content on every system.
        (false, false, v, scrolls, false),
        (true, false, v, scrolls, false),
        (true, true, v, scrolls, false),
        (false, true, v, scrolls, false),
    ];
    for (hides, always, axis, metrics, expected) in cases {
        assert_eq!(
            takes_strip(hides, always, axis, metrics),
            expected,
            "hiding {hides}, always {always}, {axis:?}, {metrics:?}"
        );
    }
}
