// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `Slider` control: a track with a thumb that picks a number in a
//! range. The caller owns the value. A drag shows its value in the
//! control but reports it once, when the button comes up; a key press
//! reports its step at once. The window therefore never sees a stream of
//! values from one drag.

use crate::flex::h_flex;
use crate::text::label::ScaleStyled;
use std::rc::Rc;
use torchsnap_ui_kit::tokens::TextSize;

use gpui::{
    App, Bounds, DispatchPhase, ElementId, Entity, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder,
    px, relative,
};

use crate::a11y::{Accessible, Role};
use crate::theme;
use crate::traits::Disableable;

use super::interaction::{Ring, interactive};

// =========================================================
// Value maths
// =========================================================

// Plain `f64`s, so a table test pins the rules without a window.

/// Float noise below this is dropped, so `0.1 + 0.2` shows as `0.3`.
const NOISE: f64 = 1e9;

fn clean(value: f64) -> f64 {
    (value * NOISE).round() / NOISE
}

fn has_range(min: f64, max: f64) -> bool {
    (max - min).is_finite() && max > min
}

fn has_grid(step: f64) -> bool {
    step.is_finite() && step > 0.0
}

/// Moves `value` onto the grid `min + n * step` and into `min..=max`. The
/// last grid point at or below `max` is the largest value, as in an HTML
/// range input. A zero, negative or non-finite `step` means no grid. A
/// range that is empty or not finite gives `min`.
pub(crate) fn snap(value: f64, min: f64, max: f64, step: f64) -> f64 {
    if !has_range(min, max) || value.is_nan() {
        return min;
    }
    let value = value.clamp(min, max);
    if !has_grid(step) {
        return value;
    }
    // The epsilon keeps a range that is a whole number of steps from
    // losing its last point to a rounding error.
    let last = min + ((max - min) / step + 1e-9).floor() * step;
    let points = ((value - min) / step).round();
    clean((min + points * step).min(last))
}

/// Where `value` sits in `min..=max`, from 0 to 1. An empty range gives 0.
pub(crate) fn fraction(value: f64, min: f64, max: f64) -> f64 {
    if !has_range(min, max) || value.is_nan() {
        return 0.0;
    }
    ((value - min) / (max - min)).clamp(0.0, 1.0)
}

/// The value of a pointer at `fraction` of the way along the track.
pub(crate) fn value_at(fraction: f64, min: f64, max: f64, step: f64) -> f64 {
    snap(min + fraction * (max - min), min, max, step)
}

/// The most grid steps one page key moves.
const MAX_PAGE_STEPS: f64 = 10.0;

/// What a key asks for, or `None` if the slider has no use for it. An
/// arrow key goes to the next grid point in its direction, so a value
/// that sits off the grid still moves.
///
/// A page key moves a tenth of the range in whole steps, at least one
/// step and at most ten, so a slider with a wide step still moves by a
/// step and a fine grid does not jump across the range. Without a grid it
/// moves a tenth of the range.
pub(crate) fn key_target(key: &str, value: f64, min: f64, max: f64, step: f64) -> Option<f64> {
    let (direction, page) = match key {
        "home" => return Some(snap(min, min, max, step)),
        "end" => return Some(snap(max, min, max, step)),
        "right" | "up" => (1.0, false),
        "left" | "down" => (-1.0, false),
        "pageup" => (1.0, true),
        "pagedown" => (-1.0, true),
        _ => return None,
    };
    let target = if has_grid(step) && has_range(min, max) {
        let steps = if page {
            // The epsilon keeps a range that is a whole number of tenths
            // from losing a step to a rounding error.
            ((max - min) / 10.0 / step + 1e-9)
                .floor()
                .clamp(1.0, MAX_PAGE_STEPS)
        } else {
            1.0
        };
        let position = (value - min) / step;
        let points = if direction > 0.0 {
            (position + 1e-9).floor() + steps
        } else {
            (position - 1e-9).ceil() - steps
        };
        min + points * step
    } else {
        // Without a grid an arrow moves a hundredth of the range and a
        // page a tenth.
        let share = if page { 10.0 } else { 100.0 };
        value + direction * (max - min) / share
    };
    Some(snap(target, min, max, step))
}

// =========================================================
// The control
// =========================================================

type Formatter = Rc<dyn Fn(f64) -> String>;
type ChangeHandler = Rc<dyn Fn(&f64, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    accessible: Accessible,
    format: Option<Formatter>,
    on_change: Option<ChangeHandler>,
}

impl Slider {
    pub const HEIGHT: f32 = 20.0;
    pub const THUMB: f32 = 14.0;

    pub fn new(
        id: impl Into<ElementId>,
        value: f64,
        min: f64,
        max: f64,
        aria_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            min,
            max,
            step: 1.0,
            accessible: Accessible::labelled(Role::Slider, aria_label),
            format: None,
            on_change: None,
        }
    }

    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    #[must_use]
    pub fn format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.format = Some(Rc::new(format));
        self
    }

    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    #[cfg(test)]
    pub(crate) fn accessible(&self) -> &Accessible {
        &self.accessible
    }
}

/// The corner radius of the slider's track, which its focus ring follows.
/// The fixed size of the track's rail, as `h-1.5` of the web build.
const RAIL_HEIGHT: f32 = 6.0;

/// The least width of the value text, so the track does not jump while
/// a value gains a digit.
const MIN_LABEL_WIDTH: f32 = 48.0;

/// What a slider keeps between frames, under its id.
#[derive(Default)]
struct SliderState {
    /// The value under the pointer while a drag runs. It is shown but
    /// not reported until the button comes up.
    drag: Option<f64>,
    /// Where the track was painted last, to turn a pointer position into
    /// a value.
    track: Bounds<Pixels>,
}

impl SliderState {
    /// The value a pointer at window `x` stands for. The thumb's centre
    /// travels the track less half a thumb at each end.
    fn value_at(&self, x: Pixels, min: f64, max: f64, step: f64) -> f64 {
        let travel = f64::from(self.track.size.width) - f64::from(Slider::THUMB);
        let along = f64::from(x - self.track.origin.x) - f64::from(Slider::THUMB) / 2.0;
        let fraction = if travel > 0.0 { along / travel } else { 0.0 };
        value_at(fraction.clamp(0.0, 1.0), min, max, step)
    }
}

/// Whole numbers without a fraction (`30`, not `30.0`).
fn plain(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Ends a drag, reporting the value it reached if the caller does not
/// show it yet.
fn end_drag(
    state: &Entity<SliderState>,
    shown: f64,
    on_change: &Option<ChangeHandler>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(reached) = state.update(cx, |state, cx| {
        cx.notify();
        state.drag.take()
    }) else {
        return;
    };
    if let (Some(on_change), true) = (on_change, reached != shown) {
        on_change(&reached, window, cx);
    }
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = theme::palette(cx);
        // The focus ring follows the track's corners.
        let track_radius = crate::theme::metrics(cx).radius_sm;
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| SliderState::default());
        let Slider {
            id,
            value,
            min,
            max,
            step,
            accessible,
            format,
            on_change,
        } = self;
        let disabled = accessible.disabled;

        // A value outside the range shows at the nearest end; one off the
        // grid shows where it is.
        let value = snap(value, min, max, 0.0);
        let dragging = state.read(cx).drag.filter(|_| !disabled);
        let shown = dragging.unwrap_or(value);
        let text = match &format {
            Some(format) => format(shown),
            None => plain(shown),
        };
        let at = fraction(shown, min, max);

        // The thumb stands after a gap of `at` of a box that stops one thumb
        // short of the right end, so its left edge at `at` of that box puts
        // its centre where the pointer maps to. The box centres it across.
        let thumb = div()
            .debug_selector(|| "slider-thumb".into())
            .flex_none()
            .size(px(Self::THUMB))
            .rounded_full()
            .bg(palette.on_accent)
            .border_1()
            .border_color(palette.border)
            .shadow_sm();

        let paint_state = state.clone();
        let prepaint_state = state.clone();
        let paint_on_change = on_change.clone();
        let ring = Ring::kept((id.clone(), "focus"), f32::from(track_radius), window, cx);
        let track = div()
            .id(id)
            .debug_selector(|| "slider-track".into())
            .relative()
            .flex_1()
            .h(px(Self::HEIGHT))
            .rounded(track_radius)
            .aria_numeric_value(value)
            .aria_min_numeric_value(min)
            .aria_max_numeric_value(max)
            .aria_numeric_value_step(step)
            .aria_value(text.clone())
            .child(
                canvas(
                    move |bounds, _, cx| {
                        prepaint_state.update(cx, |state, _| state.track = bounds);
                    },
                    move |_, _, window, cx| {
                        // The pointer leaves the narrow track while it drags,
                        // so the listeners live on the window and only for as
                        // long as a drag runs.
                        if paint_state.read(cx).drag.is_none() {
                            return;
                        }
                        let (state, on_change) = (paint_state.clone(), paint_on_change.clone());
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase != DispatchPhase::Capture {
                                return;
                            }
                            if event.pressed_button != Some(MouseButton::Left) {
                                // The button came up outside the window.
                                end_drag(&state, value, &on_change, window, cx);
                                return;
                            }
                            state.update(cx, |state, cx| {
                                if state.drag.is_some() {
                                    state.drag =
                                        Some(state.value_at(event.position.x, min, max, step));
                                    cx.notify();
                                }
                            });
                        });
                        let (state, on_change) = (paint_state.clone(), paint_on_change.clone());
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture {
                                end_drag(&state, value, &on_change, window, cx);
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div().absolute().size_full().flex().items_center().child(
                    div()
                        .w_full()
                        .h(px(RAIL_HEIGHT))
                        .rounded_full()
                        .bg(palette.surface_subtle)
                        .child(
                            div()
                                .h_full()
                                .w(relative(at as f32))
                                .rounded_full()
                                .bg(palette.accent),
                        ),
                ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right(px(Self::THUMB))
                    .flex()
                    .items_center()
                    .child(div().flex_none().w(relative(at as f32)))
                    .child(thumb),
            );

        let track = interactive(track, accessible, None, ring, cx).when(!disabled, |track| {
            let down_state = state.clone();
            let key_on_change = on_change.clone();
            track
                .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                    down_state.update(cx, |state, cx| {
                        state.drag = Some(state.value_at(event.position.x, min, max, step));
                        cx.notify();
                    });
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let modifiers = event.keystroke.modifiers;
                    if modifiers.control || modifiers.alt || modifiers.platform {
                        return;
                    }
                    let Some(target) = key_target(&event.keystroke.key, value, min, max, step)
                    else {
                        return;
                    };
                    cx.stop_propagation();
                    if let (Some(on_change), true) = (&key_on_change, target != value) {
                        on_change(&target, window, cx);
                    }
                })
        });

        h_flex()
            .items_center()
            .gap(px(12.))
            .w_full()
            .child(track)
            .child(
                div()
                    .min_w(px(MIN_LABEL_WIDTH))
                    .flex_none()
                    .text_right()
                    .text_scale(TextSize::Md, &crate::theme::metrics(cx))
                    .text_color(palette.text_secondary)
                    .whitespace_nowrap()
                    .child(text),
            )
    }
}

/// A disabled slider takes no focus and reports no change.
impl Disableable for Slider {
    fn disabled(mut self, disabled: bool) -> Self {
        self.accessible.disabled = disabled;
        self
    }
}

#[cfg(test)]
#[path = "slider_tests.rs"]
mod tests;
