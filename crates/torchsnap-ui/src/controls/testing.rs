// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Shared steps of the control tests: draw one control in the layout
//! probe, then click it, focus it by Tab and press keys the way a person
//! does.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AnyView, Bounds, Context, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, Keystroke, Modifiers, ParentElement, Pixels, Render, Styled, VisualTestContext,
    Window, div, px,
};

pub(crate) use crate::test_support::ring::{keyboard_input, logical, ring_quad};

/// Counts how often a handler ran.
#[derive(Clone, Default)]
pub(crate) struct Count(Rc<Cell<usize>>);

impl Count {
    pub(crate) fn bump(&self) {
        self.0.set(self.0.get() + 1);
    }

    pub(crate) fn get(&self) -> usize {
        self.0.get()
    }
}

/// Wraps `control` so that it keeps its own width (the probe stretches
/// its content across the card) and can be found by [`click`].
pub(crate) fn target(control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .child(div().debug_selector(|| "target".into()).child(control))
        .into_any_element()
}

/// A click in the middle of the control [`target`] wrapped.
pub(crate) fn click(cx: &mut VisualTestContext) {
    click_selector(cx, "target");
}

/// A click in the middle of the element with the debug selector `selector`.
pub(crate) fn click_selector(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx.debug_bounds(selector).expect("the element was laid out");
    cx.simulate_click(bounds.center(), Modifiers::default());
}

/// Moves focus to the first tab stop, the way Tab does from a fresh
/// window, and draws the frame that registers its key handlers. The Tab
/// key down comes first because a focus ring shows only after keyboard
/// input.
pub(crate) fn focus_first_tab_stop(cx: &mut VisualTestContext) {
    focus_tab_stop(cx, 1);
}

/// Like [`focus_first_tab_stop`], for the `n`th tab stop.
pub(crate) fn focus_tab_stop(cx: &mut VisualTestContext, n: usize) {
    // The tab order is collected while a frame paints.
    cx.run_until_parked();
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse("tab").expect("tab is a valid key"),
        is_held: false,
        prefer_character_input: false,
    });
    for _ in 0..n {
        cx.update(|window, cx| window.focus_next(cx));
        cx.run_until_parked();
    }
}

/// Presses and releases `key` (a GPUI keystroke such as `enter`). The
/// focused element's keyboard click fires on the release.
pub(crate) fn press(cx: &mut VisualTestContext, key: &str) {
    let keystroke = Keystroke::parse(key).expect("the test names a valid key");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
}

/// Whether some painted quad has a border in `colour`.
pub(crate) fn paints_border(cx: &mut VisualTestContext, colour: gpui::Hsla) -> bool {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.border_color == colour && quad.border_widths.top.0 > 0.0)
    })
}

/// The clip of the focus ring's quad in the last frame, in logical pixels.
pub(crate) fn ring_clip(cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        let scale = window.scale_factor();
        window
            .painted_quads()
            .into_iter()
            .find(|quad| {
                crate::test_support::ring::is_ring(quad.border_color, ring)
                    && quad.border_widths.top.0 > 0.0
            })
            .map(|quad| logical(quad.content_mask.bounds, scale))
    })
}

/// Where the last quad of the focus ring sits in the paint order of the
/// last frame. GPUI splits the ring into several quads, and the last one
/// overlaps the fill of a neighbour to the right.
pub(crate) fn ring_order(cx: &mut VisualTestContext) -> Option<usize> {
    cx.update(|window, cx| {
        let ring = crate::theme::palette(cx).focus_ring;
        window.painted_quads().iter().rposition(|quad| {
            crate::test_support::ring::is_ring(quad.border_color, ring)
                && quad.border_widths.top.0 > 0.0
        })
    })
}

/// Where the last quad with a fill that covers exactly the element named
/// by `selector` sits in the paint order of the last frame.
pub(crate) fn fill_order(cx: &mut VisualTestContext, selector: &'static str) -> Option<usize> {
    let wanted = cx.debug_bounds(selector)?;
    cx.update(|window, _| {
        let scale = window.scale_factor();
        window.painted_quads().iter().rposition(|quad| {
            let bounds = logical(quad.bounds, scale);
            !quad.background.is_transparent()
                && (f32::from(bounds.origin.x) - f32::from(wanted.origin.x)).abs() < 0.51
                && (f32::from(bounds.origin.y) - f32::from(wanted.origin.y)).abs() < 0.51
                && (f32::from(bounds.size.width) - f32::from(wanted.size.width)).abs() < 0.51
                && (f32::from(bounds.size.height) - f32::from(wanted.size.height)).abs() < 0.51
        })
    })
}

/// Where the last quad filled with the solid `colour` sits in the paint
/// order of the last frame.
pub(crate) fn solid_order(cx: &mut VisualTestContext, colour: gpui::Hsla) -> Option<usize> {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .rposition(|quad| quad.background.as_solid() == Some(colour))
    })
}

/// A window with one view on the card colour, for [`ring_pixels`].
struct RingWindow {
    view: AnyView,
}

impl Render for RingWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p(px(16.))
            .bg(crate::theme::palette(cx).surface)
            .child(self.view.clone())
    }
}

/// A view that draws what `build` returns, so that a plain element can
/// stand in for a [`RingWindow`]'s content.
struct Plain {
    build: fn() -> AnyElement,
}

impl Render for Plain {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        (self.build)()
    }
}

/// How many pixels of the focus ring colour the control `build` draws
/// before and after Tab has moved focus to its `n`th tab stop. The ring
/// is an inset shadow, which the test platform does not record as a quad,
/// so the pixels are rendered with the headless Metal renderer.
///
/// A control whose own fill is the ring colour already has such pixels
/// before the focus, so a test compares the two counts.
pub(crate) fn ring_pixels(build: fn() -> AnyElement, n: usize) -> (usize, usize) {
    use gpui::AppContext as _;

    ring_pixels_of_view(move |_, cx| cx.new(|_| Plain { build }).into(), n)
}

/// Like [`ring_pixels`], for a view that `make` creates once per window
/// (an entity that owns a focus handle, such as the text field).
pub(crate) fn ring_pixels_of_view(
    make: impl Fn(&mut Window, &mut gpui::App) -> AnyView + Clone + 'static,
    n: usize,
) -> (usize, usize) {
    use crate::test_support::screenshot::{Scene, capture};
    use gpui::AppContext as _;

    let colour = Rc::new(Cell::new(gpui::Rgba::default()));
    let count = |tab_stops: usize| {
        let drive_colour = colour.clone();
        let make = make.clone();
        let image = capture(Scene {
            size: gpui::size(px(320.), px(120.)),
            appearance: gpui::WindowAppearance::Light,
            setup: |_: &mut gpui::App| {},
            build: move |window: &mut Window, cx: &mut gpui::App| {
                let view = make(window, cx);
                cx.new(|_| RingWindow { view })
            },
            drive: move |cx: &mut gpui::HeadlessAppContext,
                         handle: &gpui::WindowHandle<RingWindow>| {
                drive_colour.set(cx.update(|cx| crate::theme::palette(cx).focus_ring.into()));
                cx.update_window((*handle).into(), |_, window, cx| {
                    if tab_stops > 0 {
                        window.dispatch_keystroke(
                            Keystroke::parse("tab").expect("tab is a valid key"),
                            cx,
                        );
                    }
                    for _ in 0..tab_stops {
                        window.focus_next(cx);
                    }
                })
                .expect("the window is open");
            },
            view: std::marker::PhantomData,
        });
        let ring = colour.get();
        let near = |channel: u8, expected: f32| (f32::from(channel) - expected * 255.).abs() <= 3.;
        image
            .pixels()
            .filter(|pixel| {
                near(pixel[0], ring.r) && near(pixel[1], ring.g) && near(pixel[2], ring.b)
            })
            .count()
    };
    (count(0), count(n))
}

/// Focuses the first tab stop from the keyboard and returns the bounds
/// of each element named by `selectors` before and after. The focus ring
/// must not move or resize anything, so the two lists are equal.
pub(crate) fn bounds_around_focus(
    cx: &mut VisualTestContext,
    selectors: &[&'static str],
) -> (Vec<Bounds<Pixels>>, Vec<Bounds<Pixels>>) {
    let measure = |cx: &mut VisualTestContext| {
        selectors
            .iter()
            .map(|selector| cx.debug_bounds(selector).expect("the element was laid out"))
            .collect::<Vec<_>>()
    };
    let before = measure(cx);
    focus_first_tab_stop(cx);
    (before, measure(cx))
}

/// Whether some painted quad is filled with the solid `colour`.
pub(crate) fn paints_background(cx: &mut VisualTestContext, colour: gpui::Hsla) -> bool {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .any(|quad| quad.background.as_solid() == Some(colour))
    })
}

/// The width a control takes when it keeps its natural width.
pub(crate) fn laid_out_width<E: IntoElement>(
    cx: &mut gpui::TestAppContext,
    build: impl Fn() -> E + 'static,
) -> f32 {
    let (_, cx) = crate::test_support::probe(cx, move || target(build()));
    let bounds = cx.debug_bounds("target").expect("the control was laid out");
    f32::from(bounds.size.width)
}
