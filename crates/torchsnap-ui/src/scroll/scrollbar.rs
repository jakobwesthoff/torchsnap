// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overlay scrollbar.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Bounds, DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px,
};

use super::source::ScrollSource;
use crate::theme::{Theme, palette};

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

/// How long the fade-out takes. With Reduce Motion on there is no fade:
/// the thumb vanishes once [`IDLE_BEFORE_FADE`] has passed.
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
pub fn thumb_opacity(
    auto_hide: bool,
    reduce_motion: bool,
    since_activity: Duration,
    engaged: bool,
) -> f32 {
    if !auto_hide || engaged {
        return 1.0;
    }
    if reduce_motion {
        return if since_activity < IDLE_BEFORE_FADE {
            1.0
        } else {
            0.0
        };
    }
    let fading = since_activity.saturating_sub(IDLE_BEFORE_FADE);
    1.0 - (fading.as_secs_f32() / FADE_DURATION.as_secs_f32()).min(1.0)
}

// =========================================================
// The element
// =========================================================

/// Width of the strip along the edge that reacts to the pointer.
pub const TRACK_WIDTH: f32 = 12.0;

/// Thumb width at rest and while hovered or dragged.
const THUMB_WIDTH: f32 = 5.0;
pub const THUMB_WIDTH_ENGAGED: f32 = 8.0;

/// Debug selector of the thumb, for tests that look up its bounds.
pub const THUMB_SELECTOR: &str = "scrollbar-thumb";

#[derive(Default)]
struct ScrollbarState {
    /// The offset at the last render, to notice that something scrolled.
    last_offset: f32,
    last_activity: Option<Instant>,
    hovering: bool,
    /// How far below the thumb's top edge the pointer grabbed it. `Some`
    /// while a drag is under way.
    grab: Option<f32>,
    /// Window y of the track's top edge at the last paint, to turn pointer
    /// positions into track coordinates.
    track_top: Pixels,
    /// What the last render drew from. The paint pass compares it with the
    /// source, which only knows its size after layout.
    drawn: Option<Metrics>,
    /// Re-renders once the idle time is over when Reduce Motion rules out
    /// the animation frames that would otherwise drive the hide. Replacing
    /// the task cancels the earlier one.
    hide_timer: Option<gpui::Task<()>>,
}

/// An overlay scrollbar for any [`ScrollSource`]. It draws inside its
/// parent's right edge, so the parent must be positioned (`relative`) and
/// have the scrolling element as its content. Fades after a pause on
/// systems that hide scrollbars, shows on scroll and hover, drags, and
/// jumps on a track click.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    source: Rc<dyn ScrollSource>,
}

impl Scrollbar {
    pub fn new(id: impl Into<ElementId>, source: impl ScrollSource + 'static) -> Self {
        Self {
            id: id.into(),
            source: Rc::new(source),
        }
    }
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ScrollbarState::default());
        let metrics = self.source.metrics();
        let auto_hide = cx.should_auto_hide_scrollbars();
        let now = Instant::now();

        // The source changes its offset behind our back (wheel, keys,
        // follow-tail), so the render is where scrolling is noticed.
        let (engaged, since_activity) = state.update(cx, |s, _| {
            if (metrics.offset - s.last_offset).abs() > 0.5 {
                s.last_activity = Some(now);
            }
            s.last_offset = metrics.offset;
            s.drawn = Some(metrics);
            (
                s.hovering || s.grab.is_some(),
                s.last_activity.map(|at| now.duration_since(at)),
            )
        });
        let reduce_motion = Theme::of(cx).reduce_motion;
        let opacity = thumb_opacity(
            auto_hide,
            reduce_motion,
            since_activity.unwrap_or(Duration::MAX),
            engaged,
        );
        if auto_hide && !engaged {
            if reduce_motion {
                // No frames are requested, so a timer renders once more
                // when the thumb is due to go.
                let remaining = since_activity.and_then(|d| IDLE_BEFORE_FADE.checked_sub(d));
                let timer = remaining.map(|remaining| {
                    let state = state.clone();
                    window.spawn(cx, async move |cx| {
                        cx.background_executor().timer(remaining).await;
                        crate::released::ignore_released(
                            cx.update(|_, cx| state.update(cx, |_, cx| cx.notify())),
                        );
                    })
                });
                state.update(cx, |s, _| s.hide_timer = timer);
            } else if since_activity.is_some_and(|d| d < IDLE_BEFORE_FADE + FADE_DURATION) {
                // Nothing else renders while the thumb fades out.
                window.request_animation_frame();
            }
        }

        let track = div()
            .id(self.id.clone())
            .absolute()
            .top_0()
            .right_0()
            .bottom_0()
            .w(px(TRACK_WIDTH));
        let thumb = thumb_at(metrics);

        let palette = palette(cx);
        let width = if engaged {
            THUMB_WIDTH_ENGAGED
        } else {
            THUMB_WIDTH
        };
        let colour = palette
            .text_secondary
            .opacity(opacity * if engaged { 0.7 } else { 0.45 });

        let hover_state = state.clone();
        let down_state = state.clone();
        let down_source = self.source.clone();
        let paint_state = state.clone();
        let paint_source = self.source.clone();
        let prepaint_state = state;
        let prepaint_source = self.source.clone();

        track
            .on_hover(move |hovered, _, cx| {
                hover_state.update(cx, |s, cx| {
                    s.hovering = *hovered;
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                let metrics = down_source.metrics();
                let Some(thumb) = thumb_at(metrics) else {
                    return;
                };
                let local = f32::from(event.position.y - down_state.read(cx).track_top);
                // The source freezes its reported height before the first
                // offset change of a drag.
                down_source.drag_started();
                let grab = if (thumb.top..=thumb.top + thumb.len).contains(&local) {
                    local - thumb.top
                } else {
                    down_source.set_offset(offset_for_track_click(
                        metrics,
                        metrics.viewport,
                        local,
                    ));
                    thumb.len / 2.0
                };
                down_state.update(cx, |s, cx| {
                    s.grab = Some(grab);
                    cx.notify();
                });
                cx.stop_propagation();
            })
            .child(
                canvas(
                    move |bounds: Bounds<Pixels>, window, cx| {
                        let now = prepaint_source.metrics();
                        let stale = prepaint_state.update(cx, |s, _| {
                            s.track_top = bounds.origin.y;
                            s.drawn != Some(now)
                        });
                        if stale {
                            // The first render ran before layout and saw an
                            // empty viewport, and a list keeps measuring rows
                            // after it drew.
                            window.request_animation_frame();
                        }
                    },
                    move |_, _, window, cx| {
                        // Listeners exist only while a drag runs: the pointer
                        // leaves the narrow track as soon as it moves.
                        if paint_state.read(cx).grab.is_none() {
                            return;
                        }
                        let (state, source) = (paint_state.clone(), paint_source.clone());
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            let Some(grab) = state.read(cx).grab else {
                                return;
                            };
                            if event.pressed_button != Some(MouseButton::Left) {
                                // The button came up outside the window.
                                end_drag(&state, &*source, cx);
                                return;
                            }
                            let metrics = source.metrics();
                            let local = f32::from(event.position.y - state.read(cx).track_top);
                            source.set_offset(offset_for_drag(
                                metrics,
                                metrics.viewport,
                                local,
                                grab,
                            ));
                            state.update(cx, |_, cx| cx.notify());
                        });
                        let (state, source) = (paint_state.clone(), paint_source.clone());
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Capture {
                                end_drag(&state, &*source, cx);
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .when_some(thumb.filter(|_| opacity > 0.0), |track, thumb| {
                track.child(
                    div()
                        .debug_selector(|| THUMB_SELECTOR.into())
                        .absolute()
                        .top(px(thumb.top))
                        .right(px((TRACK_WIDTH - width) / 2.0))
                        .w(px(width))
                        .h(px(thumb.len))
                        .rounded_full()
                        .bg(colour),
                )
            })
    }
}

fn thumb_at(metrics: Metrics) -> Option<Thumb> {
    thumb(metrics, metrics.viewport)
}

fn end_drag(state: &gpui::Entity<ScrollbarState>, source: &dyn ScrollSource, cx: &mut App) {
    if state.read(cx).grab.is_none() {
        return;
    }
    source.drag_ended();
    state.update(cx, |s, cx| {
        s.grab = None;
        cx.notify();
    });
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
}
