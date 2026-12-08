// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overlay scrollbar.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Axis, Bounds, DispatchPhase, ElementId, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce,
    StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px,
};

use super::source::ScrollSource;
use crate::primitive::style;
use crate::theme::{Theme, palette};

// =========================================================
// Scroll maths
// =========================================================

// The maths works on plain `f32` pixels so a table test can pin it
// without a window.

/// The shortest thumb. Below this a long list would leave a sliver nobody
/// can grab.
pub const MIN_THUMB_LEN: f32 = 24.0;

/// How long the thumb stays fully visible after the pointer left the
/// bar or a drag of the thumb ended.
pub const FADE_DELAY: Duration = Duration::from_millis(900);

/// How long the fade-out takes. With Reduce Motion on there is no fade:
/// the thumb vanishes once [`FADE_DELAY`] has passed.
pub const FADE_DURATION: Duration = Duration::from_millis(250);

/// The gap between the thumb and each end of the track at the start and end
/// of the range, so the thumb's rounded end does not touch the scroll
/// view's edge.
pub const TRACK_INSET: f32 = 2.0;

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

/// The length of the track the thumb moves in: the track less
/// [`TRACK_INSET`] at each end.
fn inset_track_len(track_len: f32) -> f32 {
    (track_len - 2.0 * TRACK_INSET).max(0.0)
}

/// The length of a track that gives up `start_inset` and `end_inset` of a
/// `viewport` at its ends, or 0 when the insets leave nothing.
pub fn track_len(viewport: f32, start_inset: f32, end_inset: f32) -> f32 {
    (viewport - start_inset - end_inset).max(0.0)
}

/// The thumb for `metrics` in a track of `track_len`, or `None` when the
/// content fits and no scrollbar is needed, or the track is too short to
/// leave any length for a thumb inside its insets.
pub fn thumb(metrics: Metrics, track_len: f32) -> Option<Thumb> {
    let inner_len = inset_track_len(track_len);
    if !metrics.is_scrollable() || inner_len <= 0.0 {
        return None;
    }
    let len = thumb_len(metrics, inner_len);
    let progress = (metrics.offset / metrics.max_offset()).clamp(0.0, 1.0);
    Some(Thumb {
        top: TRACK_INSET + (inner_len - len) * progress,
        len,
    })
}

/// The thumb is as long as the share of the content the viewport shows,
/// within the minimum and the track inside the insets, `inner_len`.
fn thumb_len(metrics: Metrics, inner_len: f32) -> f32 {
    let proportional = inner_len * metrics.viewport / metrics.content;
    proportional.max(MIN_THUMB_LEN).min(inner_len)
}

/// The offset that puts the thumb's top edge at `thumb_top`. A top inside
/// an inset counts as the end of the travel.
pub fn offset_for_thumb_top(metrics: Metrics, track_len: f32, thumb_top: f32) -> f32 {
    let inner_len = inset_track_len(track_len);
    let travel = inner_len - thumb_len(metrics, inner_len);
    if !metrics.is_scrollable() || travel <= 0.0 {
        return 0.0;
    }
    (thumb_top - TRACK_INSET).clamp(0.0, travel) / travel * metrics.max_offset()
}

/// The offset after a click at `click_y` in the track. The thumb centres
/// on the click.
pub fn offset_for_track_click(metrics: Metrics, track_len: f32, click_y: f32) -> f32 {
    let half = thumb_len(metrics, inset_track_len(track_len)) / 2.0;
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
        return if since_activity < FADE_DELAY {
            1.0
        } else {
            0.0
        };
    }
    let fading = since_activity.saturating_sub(FADE_DELAY);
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

/// Debug selectors of the thumb of a vertical and of a horizontal bar, for
/// tests that look up its bounds.
pub const THUMB_SELECTOR: &str = "scrollbar-thumb";
pub const THUMB_SELECTOR_HORIZONTAL: &str = "scrollbar-thumb-horizontal";

/// How strongly the track of an always visible bar shows, as the opacity
/// of the secondary text colour.
pub(crate) const TRACK_OPACITY: f32 = 0.08;

#[derive(Default)]
struct ScrollbarState {
    /// When the pointer last left the bar or ended a drag, from which the
    /// bar stays for [`FADE_DELAY`] and then fades.
    last_activity: Option<Instant>,
    hovering: bool,
    /// How far below the thumb's top edge the pointer grabbed it. `Some`
    /// while a drag is under way.
    grab: Option<f32>,
    /// Window coordinate of the track's start along its axis at the last
    /// paint, to turn pointer positions into track coordinates.
    track_start: Pixels,
    /// What the last render drew from. The paint pass compares it with the
    /// source, which only knows its size after layout.
    drawn: Option<Metrics>,
    /// Re-renders once the idle time is over when Reduce Motion rules out
    /// the animation frames that would otherwise drive the hide. Replacing
    /// the task cancels the earlier one.
    hide_timer: Option<gpui::Task<()>>,
}

impl ScrollbarState {
    /// The pointer entered or left the edge strip. The bar starts its fade
    /// as the pointer leaves.
    fn hover(&mut self, hovering: bool, now: Instant) {
        if self.hovering && !hovering {
            self.last_activity = Some(now);
        }
        self.hovering = hovering;
    }

    /// A drag of the thumb ended. The pointer has mostly left the narrow
    /// strip by then, so the bar starts its fade here.
    fn release(&mut self, now: Instant) {
        self.last_activity = Some(now);
        self.grab = None;
    }

    /// The pointer is on the bar or drags its thumb, which keeps it shown
    /// and wide.
    fn engaged(&self) -> bool {
        self.hovering || self.grab.is_some()
    }

    fn since_activity(&self, now: Instant) -> Option<Duration> {
        self.last_activity.map(|at| now.duration_since(at))
    }
}

/// Whether the system hides idle scrollbars. GPUI's test platform always
/// says no, so window tests can answer in its place.
fn system_hides_scrollbars(cx: &App) -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(hides) = crate::test_support::scrollbars::answer() {
        return hides;
    }
    cx.should_auto_hide_scrollbars()
}

/// When a bar shows. The system's setting decides only for
/// [`FollowSystem`](Self::FollowSystem): macOS reports it by whether a
/// mouse is attached and by the user's choice, so a window that must look
/// the same with every mouse picks one of the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScrollbarVisibility {
    /// What the system reports: a bar that is always shown, with a strip,
    /// or one that shows while the pointer is in the edge strip.
    #[default]
    FollowSystem,
    /// Only while the pointer is in the edge strip or drags the thumb,
    /// then it fades, whatever the system says. The bar takes no strip.
    OnHover,
    /// Always shown, with a strip of its own beside the content, whatever
    /// the system says.
    Always,
    /// Draws nothing and takes no strip, and has no hit area. The wheel,
    /// the trackpad and the keyboard still scroll.
    Never,
}

/// What a [`ScrollbarVisibility`] comes to once the system has answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Presence {
    /// Shown all the time, with a strip.
    Constant,
    /// Shown while the pointer is on it, then faded.
    Fading,
    Absent,
}

impl ScrollbarVisibility {
    fn presence(self, system_hides: bool) -> Presence {
        match self {
            Self::Always => Presence::Constant,
            Self::OnHover => Presence::Fading,
            Self::Never => Presence::Absent,
            Self::FollowSystem if system_hides => Presence::Fading,
            Self::FollowSystem => Presence::Constant,
        }
    }
}

/// Whether a bar gets a strip of its own beside or under the content. A
/// bar that is always shown lies over the content, so the last line or
/// column would sit under it. The strip keeps it clear, as the Mac does
/// when set to show scrollbars always. Only an axis that scrolls needs
/// it, and `metrics` are those of that axis, so the rule is the same for
/// both.
///
/// `metrics` come from the last layout. A strip narrows the viewport, so
/// an axis whose content just fit may scroll because of it, and then it
/// keeps the strip until the content shrinks. That hysteresis is
/// accepted.
fn takes_strip(visibility: ScrollbarVisibility, hides: bool, metrics: Metrics) -> bool {
    visibility.presence(hides) == Presence::Constant && metrics.is_scrollable()
}

/// [`takes_strip`] with the system's answer. The scroll components and the
/// panels that draw a [`Scrollbar`] of their own call this with the
/// bar's visibility to reserve [`TRACK_WIDTH`] on an axis.
pub fn reserves_strip(cx: &App, visibility: ScrollbarVisibility, metrics: Metrics) -> bool {
    takes_strip(visibility, system_hides_scrollbars(cx), metrics)
}

/// An overlay scrollbar for any [`ScrollSource`]. A vertical bar draws
/// inside its parent's right edge, a horizontal one inside its bottom
/// edge, so the parent must be positioned (`relative`) and have the
/// scrolling element as its content. On a system that hides idle
/// scrollbars, the bar shows only while the pointer is in the strip
/// along that edge or drags the thumb, not while the content scrolls, and
/// fades after a pause once the pointer has left; a system set to show
/// scrollbars always keeps it shown. [`ScrollbarVisibility`] overrides the
/// system. The bar drags, and jumps on a track click.
#[derive(IntoElement)]
pub struct Scrollbar {
    id: ElementId,
    source: Rc<dyn ScrollSource>,
    axis: Axis,
    visibility: ScrollbarVisibility,
    corner: bool,
    /// What the track gives up at its start and at its end.
    insets: (f32, f32),
}

impl Scrollbar {
    /// A vertical bar over `source`.
    pub fn new(id: impl Into<ElementId>, source: impl ScrollSource + 'static) -> Self {
        Self {
            id: id.into(),
            source: Rc::new(source),
            axis: Axis::Vertical,
            visibility: ScrollbarVisibility::default(),
            corner: false,
            insets: (0.0, 0.0),
        }
    }

    /// Runs along the bottom edge. The source reports the horizontal axis,
    /// such as [`super::source::Horizontal`].
    #[must_use]
    pub fn horizontal(mut self) -> Self {
        self.axis = Axis::Horizontal;
        self
    }

    /// When the bar shows. [`ScrollbarVisibility::Always`] shows the track
    /// even when nothing scrolls and never fades the thumb: CSS's
    /// `overflow: scroll`.
    #[must_use]
    pub fn visibility(mut self, visibility: ScrollbarVisibility) -> Self {
        self.visibility = visibility;
        self
    }

    /// Keeps the track `start` points from the parent's start and `end`
    /// points from its end. A scroll area that runs under a transparent
    /// title bar or into the rounded corners of its window uses it so the
    /// thumb stays in the visible part of the edge.
    #[must_use]
    pub fn inset(mut self, start: f32, end: f32) -> Self {
        self.insets = (start, end);
        self
    }

    /// Stops [`TRACK_WIDTH`] short of the parent's far end, where the bar
    /// of the other axis has its strip. The track would run over that
    /// strip otherwise, and both tracks would meet in the corner.
    #[must_use]
    pub(crate) fn short_of_corner(mut self) -> Self {
        self.corner = true;
        self
    }
}

/// The coordinate of `point` along `axis`.
fn along(axis: Axis, point: Point<Pixels>) -> Pixels {
    match axis {
        Axis::Vertical => point.y,
        Axis::Horizontal => point.x,
    }
}

impl RenderOnce for Scrollbar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| ScrollbarState::default());
        let metrics = self.source.metrics();
        let presence = self.visibility.presence(system_hides_scrollbars(cx));
        if presence == Presence::Absent {
            return div().absolute().size_0().into_any_element();
        }
        let auto_hide = presence == Presence::Fading;
        let now = Instant::now();

        let (engaged, since_activity) = state.update(cx, |s, _| {
            s.drawn = Some(metrics);
            (s.engaged(), s.since_activity(now))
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
                let remaining = since_activity.and_then(|d| FADE_DELAY.checked_sub(d));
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
            } else if since_activity.is_some_and(|d| d < FADE_DELAY + FADE_DURATION) {
                // Nothing else renders while the thumb fades out.
                window.request_animation_frame();
            }
        }

        // A bar over the content, as on a hiding system, has no strip to
        // keep it out of the corner, so with bars on both axes the two
        // tracks overlap there. TODO: leave a corner square free in that
        // case too, with the first view that scrolls both ways.
        let axis = self.axis;
        let (start_inset, end_inset) = self.insets;
        let corner = if self.corner { px(TRACK_WIDTH) } else { px(0.) };
        // The far end of the track keeps clear of the corner strip and of
        // the inset.
        let far_end = corner + px(end_inset);
        let track = div().id(self.id.clone()).absolute();
        let track = match axis {
            Axis::Vertical => track
                .top(px(start_inset))
                .right_0()
                .bottom(far_end)
                .w(px(TRACK_WIDTH)),
            Axis::Horizontal => track
                .left(px(start_inset))
                .right(far_end)
                .bottom_0()
                .h(px(TRACK_WIDTH)),
        };
        let thumb = thumb_at(metrics, start_inset, end_inset);

        let palette = palette(cx);
        let track = track.when(self.visibility == ScrollbarVisibility::Always, |track| {
            track.bg(style::tint(palette.text_secondary, TRACK_OPACITY))
        });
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
                    s.hover(*hovered, Instant::now());
                    cx.notify();
                });
            })
            .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                let metrics = down_source.metrics();
                let Some(thumb) = thumb_at(metrics, start_inset, end_inset) else {
                    return;
                };
                let local =
                    f32::from(along(axis, event.position) - down_state.read(cx).track_start);
                // The source freezes its reported height before the first
                // offset change of a drag.
                down_source.drag_started();
                let grab = if (thumb.top..=thumb.top + thumb.len).contains(&local) {
                    local - thumb.top
                } else {
                    down_source.set_offset(
                        offset_for_track_click(
                            metrics,
                            track_len(metrics.viewport, start_inset, end_inset),
                            local,
                        ),
                        cx,
                    );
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
                            s.track_start = along(axis, bounds.origin);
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
                            let local =
                                f32::from(along(axis, event.position) - state.read(cx).track_start);
                            source.set_offset(
                                offset_for_drag(
                                    metrics,
                                    track_len(metrics.viewport, start_inset, end_inset),
                                    local,
                                    grab,
                                ),
                                cx,
                            );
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
                // The thumb stands in a strip of the track's width, which
                // centres it as it widens.
                let strip = div().absolute().flex().justify_center();
                let (strip, bar) = match axis {
                    Axis::Vertical => (
                        strip
                            .top(px(thumb.top))
                            .right_0()
                            .w(px(TRACK_WIDTH))
                            .h(px(thumb.len)),
                        div()
                            .debug_selector(|| THUMB_SELECTOR.into())
                            .w(px(width))
                            .h_full(),
                    ),
                    Axis::Horizontal => (
                        strip
                            .flex_col()
                            .left(px(thumb.top))
                            .bottom_0()
                            .h(px(TRACK_WIDTH))
                            .w(px(thumb.len)),
                        div()
                            .debug_selector(|| THUMB_SELECTOR_HORIZONTAL.into())
                            .h(px(width))
                            .w_full(),
                    ),
                };
                track.child(strip.child(bar.rounded_full().bg(colour)))
            })
            .into_any_element()
    }
}

fn thumb_at(metrics: Metrics, start_inset: f32, end_inset: f32) -> Option<Thumb> {
    thumb(metrics, track_len(metrics.viewport, start_inset, end_inset))
}

fn end_drag(state: &gpui::Entity<ScrollbarState>, source: &dyn ScrollSource, cx: &mut App) {
    if state.read(cx).grab.is_none() {
        return;
    }
    source.drag_ended();
    state.update(cx, |s, cx| {
        s.release(Instant::now());
        cx.notify();
    });
}

#[cfg(test)]
#[path = "scrollbar_tests.rs"]
mod tests;
