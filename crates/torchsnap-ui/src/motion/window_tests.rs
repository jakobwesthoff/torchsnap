// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Context, FocusHandle, InteractiveElement, IntoElement, Render, StatefulInteractiveElement,
    TestAppContext, VisualTestContext, WindowAppearance, div, point, px,
};

use super::*;

const FADE_DURATION: Duration = Duration::from_millis(100);

/// The alpha the window was last drawn at, or `None` for a window that
/// is not faded.
fn current_alpha(window: &Window, cx: &App) -> Option<f32> {
    cx.try_global::<Fades>()?
        .map
        .get(&key(window))
        .map(Tween::current)
}

/// A window whose root is faded, with one box in the accent colour inside it.
struct Faded {
    focus: FocusHandle,
    clicks: Rc<Cell<usize>>,
}

impl Render for Faded {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        window_fade(
            div().size_full().track_focus(&self.focus).child(
                div()
                    .id("box")
                    .w(px(50.))
                    .h(px(50.))
                    .bg(crate::theme::palette(cx).accent)
                    .on_click(move |_, _, _| clicks.set(clicks.get() + 1)),
            ),
            window,
            cx,
        )
    }
}

/// Opens a window that starts a fade-in of `duration` while it is built,
/// as the shell does, and draws its first frame.
fn open(
    duration: Duration,
    cx: &mut TestAppContext,
) -> (Rc<Cell<usize>>, FocusHandle, &mut VisualTestContext) {
    cx.update(|cx| crate::theme::Theme::force(WindowAppearance::Light, cx));
    let clicks = Rc::new(Cell::new(0));
    let handle = Rc::new(std::cell::RefCell::new(None));
    let (_, cx) = cx.add_window_view({
        let clicks = clicks.clone();
        let handle = handle.clone();
        move |window, cx| {
            fade_in(window, duration, cx);
            let focus = cx.focus_handle();
            *handle.borrow_mut() = Some(focus.clone());
            Faded { focus, clicks }
        }
    });
    let focus = handle.borrow().clone().expect("the window was built");
    // The frame that starts the clock of a fade-in comes after the first.
    draw(cx);
    draw(cx);
    (clicks, focus, cx)
}

#[gpui::test]
fn a_window_fades_out_from_the_fade_out_until_it_fades_in(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    assert!(!cx.update(|window, cx| fading_out(window, cx)));

    cx.update(|window, cx| fade_out(window, Duration::ZERO, FADE_DURATION, cx));
    assert!(cx.update(|window, cx| fading_out(window, cx)));

    cx.update(|window, cx| fade_in(window, FADE_DURATION, cx));
    assert!(!cx.update(|window, cx| fading_out(window, cx)));
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn alpha(cx: &mut VisualTestContext) -> f32 {
    cx.update(|window, cx| current_alpha(window, cx).expect("the window is faded"))
}

/// The opacity the box was painted at in the last frame. GPUI leaves a
/// quad whose colours are all transparent out of the scene (`insert_quad`,
/// Zed `be07e43ea0`), so a box at opacity 0 is not painted and counts as 0.
fn painted_alpha(cx: &mut VisualTestContext) -> f32 {
    cx.update(|window, cx| {
        let accent = crate::theme::palette(cx).accent;
        crate::test_support::quads::painted_quads(window)
            .iter()
            .filter_map(|quad| quad.background.as_solid())
            .find(|colour| colour.h == accent.h && colour.s == accent.s)
            .map(|colour| colour.a)
            .unwrap_or(0.0)
    })
}

#[gpui::test]
fn a_window_that_fades_in_is_transparent_in_its_first_frame(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    assert_eq!(painted_alpha(cx), 0.0);
    assert_eq!(alpha(cx), 0.0);
}

#[gpui::test]
fn a_hidden_window_stays_transparent_and_asks_for_no_frames_until_it_fades_in(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| crate::theme::Theme::force(WindowAppearance::Light, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        hidden(window, cx);
        Faded {
            focus: cx.focus_handle(),
            clicks: Rc::new(Cell::new(0)),
        }
    });
    draw(cx);
    let frames = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(frames, 0, "a hidden window requested frames");
    cx.executor().advance_clock(FADE_DURATION * 10);
    draw(cx);
    assert_eq!(painted_alpha(cx), 0.0);

    // The window is shown a long time after it was built.
    cx.update(|window, cx| fade_in(window, FADE_DURATION, cx));
    draw(cx);
    assert_eq!(
        alpha(cx),
        0.0,
        "the delay before the fade-in used up the fade"
    );
    cx.executor().advance_clock(FADE_DURATION / 2);
    draw(cx);
    let midway = alpha(cx);
    assert!(midway > 0.5 && midway < 1.0, "{midway}");
}

#[gpui::test]
fn the_fade_in_follows_the_clock_and_ends_opaque(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    cx.executor().advance_clock(FADE_DURATION / 2);
    draw(cx);
    let midway = painted_alpha(cx);
    assert!(
        midway > 0.5 && midway < 1.0,
        "an ease-out is past the middle at half time: {midway}"
    );
    cx.executor().advance_clock(FADE_DURATION);
    draw(cx);
    assert_eq!(painted_alpha(cx), 1.0);
    assert_eq!(alpha(cx), 1.0);
}

#[gpui::test]
fn a_running_fade_asks_for_the_next_frame_and_a_finished_one_does_not(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    let running = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert!(running > 0, "the fade requested no frame");
    cx.executor().advance_clock(FADE_DURATION * 2);
    draw(cx);
    cx.update(|window, cx| window.simulate_next_frame(cx));
    draw(cx);
    let idle = cx.update(|window, cx| window.simulate_next_frame(cx));
    assert_eq!(idle, 0, "a finished fade still requests frames");
}

#[gpui::test]
fn a_zero_duration_fade_in_is_opaque_at_once(cx: &mut TestAppContext) {
    let (_, _, cx) = open(Duration::ZERO, cx);
    assert_eq!(painted_alpha(cx), 1.0);
}

#[gpui::test]
fn a_fade_out_starts_from_where_the_fade_in_is(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    cx.executor().advance_clock(FADE_DURATION / 2);
    draw(cx);
    let midway = alpha(cx);
    cx.update(|window, cx| fade_out(window, Duration::ZERO, FADE_DURATION, cx));
    draw(cx);
    assert_eq!(alpha(cx), midway, "the fade-out did not jump");
    cx.executor().advance_clock(FADE_DURATION * 2);
    draw(cx);
    assert_eq!(alpha(cx), 0.0);
    assert_eq!(painted_alpha(cx), 0.0);
}

#[gpui::test]
fn a_fade_in_after_a_fade_out_turns_around_from_the_current_alpha(cx: &mut TestAppContext) {
    let (_, _, cx) = open(Duration::ZERO, cx);
    cx.update(|window, cx| fade_out(window, Duration::ZERO, FADE_DURATION, cx));
    draw(cx);
    cx.executor().advance_clock(FADE_DURATION / 2);
    draw(cx);
    let midway = alpha(cx);
    assert!(midway < 1.0 && midway > 0.0);
    cx.update(|window, cx| fade_in(window, FADE_DURATION, cx));
    draw(cx);
    assert_eq!(alpha(cx), midway, "the fade-in did not jump");
    cx.executor().advance_clock(FADE_DURATION * 2);
    draw(cx);
    assert_eq!(alpha(cx), 1.0);
}

#[gpui::test]
fn a_fade_out_takes_the_focus_and_the_clicks_of_the_window(cx: &mut TestAppContext) {
    let (clicks, focus, cx) = open(Duration::ZERO, cx);
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.simulate_click(point(px(10.), px(10.)), gpui::Modifiers::none());
    assert_eq!(clicks.get(), 1, "the box takes clicks before the fade-out");

    cx.update(|window, cx| fade_out(window, Duration::ZERO, FADE_DURATION, cx));
    draw(cx);
    assert!(
        !cx.update(|window, _| focus.is_focused(window)),
        "the closing window keeps its focus"
    );
    cx.simulate_click(point(px(10.), px(10.)), gpui::Modifiers::none());
    assert_eq!(clicks.get(), 1, "the closing window took a click");
}

#[gpui::test]
fn the_fade_state_goes_with_the_window(cx: &mut TestAppContext) {
    let (_, _, cx) = open(FADE_DURATION, cx);
    assert!(cx.update(|_, cx| !cx.global::<Fades>().map.is_empty()));
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(cx.cx.update(|cx| cx.global::<Fades>().map.is_empty()));
}

#[gpui::test]
fn reduce_motion_makes_the_duration_zero(cx: &mut TestAppContext) {
    cx.update(|cx| {
        assert_eq!(crate::motion::duration(FADE_DURATION, cx), FADE_DURATION);
        crate::theme::Theme::set_reduce_motion(true, cx);
        assert_eq!(crate::motion::duration(FADE_DURATION, cx), Duration::ZERO);
    });
}
