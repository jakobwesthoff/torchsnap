// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overlay scrollbar.

use std::time::Duration;

// =========================================================
// Scroll maths
// =========================================================

// The maths works on plain `f32` pixels so a table test can pin it
// without a window.

/// The shortest thumb. Below this a long list would leave a sliver nobody
/// can grab.
pub const MIN_THUMB_LEN: f32 = 24.0;

/// How long the thumb stays fully visible after the last scroll.
pub const IDLE_BEFORE_FADE: Duration = Duration::from_millis(900);

/// How long the fade-out takes.
pub const FADE_DURATION: Duration = Duration::from_millis(250);

/// What a scroll source reports, in pixels along the scrolling axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub content: f32,
    pub viewport: f32,
    /// Distance scrolled from the start, never negative.
    pub offset: f32,
}

impl Metrics {
    /// The largest offset the content allows.
    pub fn max_offset(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    pub fn is_scrollable(&self) -> bool {
        self.max_offset() > 0.0
    }
}

/// The thumb inside a track, in track coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thumb {
    pub top: f32,
    pub len: f32,
}

/// The thumb for `metrics` in a track of `track_len`, or `None` when the
/// content fits and no scrollbar is needed.
pub fn thumb(metrics: Metrics, track_len: f32) -> Option<Thumb> {
    if !metrics.is_scrollable() || track_len <= 0.0 {
        return None;
    }
    let len = thumb_len(metrics, track_len);
    let progress = (metrics.offset / metrics.max_offset()).clamp(0.0, 1.0);
    Some(Thumb {
        top: (track_len - len) * progress,
        len,
    })
}

/// The thumb is as long as the share of the content the viewport shows,
/// within the minimum and the track.
fn thumb_len(metrics: Metrics, track_len: f32) -> f32 {
    let proportional = track_len * metrics.viewport / metrics.content;
    proportional.max(MIN_THUMB_LEN).min(track_len)
}

/// The offset that puts the thumb's top edge at `thumb_top`.
pub fn offset_for_thumb_top(metrics: Metrics, track_len: f32, thumb_top: f32) -> f32 {
    let travel = track_len - thumb_len(metrics, track_len);
    if !metrics.is_scrollable() || travel <= 0.0 {
        return 0.0;
    }
    thumb_top.clamp(0.0, travel) / travel * metrics.max_offset()
}

/// The offset after a click at `click_y` in the track. The thumb centres
/// on the click.
pub fn offset_for_track_click(metrics: Metrics, track_len: f32, click_y: f32) -> f32 {
    let half = thumb_len(metrics, track_len) / 2.0;
    offset_for_thumb_top(metrics, track_len, click_y - half)
}

/// The offset while dragging: the pointer is at `pointer_y` and grabbed the
/// thumb `grab` below its top edge.
pub fn offset_for_drag(metrics: Metrics, track_len: f32, pointer_y: f32, grab: f32) -> f32 {
    offset_for_thumb_top(metrics, track_len, pointer_y - grab)
}

/// The thumb's opacity. `auto_hide` follows the system setting. A hovered
/// or dragged thumb stays opaque.
pub fn thumb_opacity(auto_hide: bool, since_activity: Duration, engaged: bool) -> f32 {
    if !auto_hide || engaged {
        return 1.0;
    }
    let fading = since_activity.saturating_sub(IDLE_BEFORE_FADE);
    1.0 - (fading.as_secs_f32() / FADE_DURATION.as_secs_f32()).min(1.0)
}

#[cfg(test)]
mod tests {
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
            let got = thumb_opacity(auto_hide, since, engaged);
            assert!(
                (got - expected).abs() < 1e-3,
                "auto_hide {auto_hide}, {since:?}, engaged {engaged}: {got}"
            );
        }
    }
}
