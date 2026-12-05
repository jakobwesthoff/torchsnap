// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fades a window by the opacity of its root element.
//!
//! The window's fade state is kept here, by GPUI window id, so the view
//! being faded holds none of it: it wraps its root in [`window_fade`]
//! and whoever opens or closes the window calls [`fade_in`] or
//! [`fade_out`].

use std::collections::HashMap;
use std::time::Duration;

use gpui::{App, Global, InteractiveElement as _, ParentElement, Styled, Window, WindowId, div};

use super::Tween;

/// The fade of every window that has one, and whether the entry of a
/// closed window is already being removed.
#[derive(Default)]
struct Fades {
    map: HashMap<WindowId, Tween>,
    watching_closes: bool,
}

impl Global for Fades {}

fn key(window: &Window) -> WindowId {
    window.window_handle().window_id()
}

/// The fades, which drop a window's entry when GPUI closes the window, so
/// no caller has to say when a window is gone.
fn fades(cx: &mut App) -> &mut Fades {
    if !cx.default_global::<Fades>().watching_closes {
        cx.global_mut::<Fades>().watching_closes = true;
        cx.on_window_closed(|cx, id| {
            cx.global_mut::<Fades>().map.remove(&id);
        })
        .detach();
    }
    cx.global_mut::<Fades>()
}

/// Draws `root` at the window's current fade and asks for the next frame
/// while the fade runs. A window that was never faded is drawn as it is.
/// While the window fades out it takes no mouse input: a full-size layer
/// over `root` swallows it, so a click cannot run an action twice.
pub fn window_fade<E: Styled + ParentElement>(root: E, window: &mut Window, cx: &mut App) -> E {
    // The same clock as the executor's timers, so a test that advances it
    // moves the fade and a window's close timer together.
    let now = cx.background_executor().now();
    let Some(tween) = fades(cx).map.get_mut(&key(window)) else {
        return root;
    };
    let alpha = tween.sample(now);
    if tween.is_running() {
        window.request_animation_frame();
    }
    let fading_out = tween.target() == 0.0;
    let root = if alpha < 1.0 {
        root.opacity(alpha)
    } else {
        root
    };
    if fading_out {
        root.child(div().absolute().top_0().left_0().size_full().occlude())
    } else {
        root
    }
}

/// Makes the window transparent and keeps it so until [`fade_in`]. Call it
/// while the window is built, so no frame before the window is on screen
/// shows it, and start the fade once it is: the fade then runs where
/// people see it and not behind the window's creation and ordering front.
pub fn hidden(window: &mut Window, cx: &mut App) {
    fades(cx).map.insert(key(window), Tween::new(0.0));
    window.refresh();
}

/// Starts fading the window in from its current alpha, which is 0 for a
/// window that was never faded. A zero `duration` shows it at once.
pub fn fade_in(window: &mut Window, duration: Duration, cx: &mut App) {
    let tween = fades(cx)
        .map
        .entry(key(window))
        .or_insert_with(|| Tween::new(0.0));
    if tween.current() == 0.0 {
        // A window that was just shown draws once at once and gets its
        // next frame only when the display starts delivering them, so
        // the fade waits for that frame.
        tween.retarget_after_next_frame(1.0, duration);
    } else {
        tween.retarget(1.0, duration);
    }
    window.refresh();
}

/// Starts fading the window out from its current alpha and takes its
/// keyboard focus, so a key pressed while it fades does nothing. A zero
/// `duration` hides it at once.
pub fn fade_out(window: &mut Window, duration: Duration, cx: &mut App) {
    fades(cx)
        .map
        .entry(key(window))
        .or_insert_with(|| Tween::new(1.0))
        .retarget(0.0, duration);
    window.blur(cx);
    window.refresh();
}

/// Whether the window fades out or stays hidden: it takes no keyboard
/// focus then.
pub fn fading_out(window: &Window, cx: &App) -> bool {
    cx.try_global::<Fades>()
        .and_then(|fades| fades.map.get(&key(window)))
        .is_some_and(|tween| tween.target() == 0.0)
}

/// Holds the window at `alpha` without moving, for tests that look at a
/// frame of the fade.
#[cfg(any(test, feature = "test-support"))]
pub fn hold_alpha(window: &mut Window, alpha: f32, cx: &mut App) {
    fades(cx).map.insert(key(window), Tween::new(alpha));
    window.refresh();
}

/// The alpha the window was last drawn at, or `None` for a window that
/// is not faded.
#[cfg(any(test, feature = "test-support"))]
pub fn current_alpha(window: &Window, cx: &App) -> Option<f32> {
    cx.try_global::<Fades>()?
        .map
        .get(&key(window))
        .map(Tween::current)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::{
        Context, FocusHandle, InteractiveElement, IntoElement, Render, StatefulInteractiveElement,
        TestAppContext, VisualTestContext, WindowAppearance, div, point, px,
    };

    use super::*;

    const FADE: Duration = Duration::from_millis(100);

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
        let (_, _, cx) = open(FADE, cx);
        assert!(!cx.update(|window, cx| fading_out(window, cx)));

        cx.update(|window, cx| fade_out(window, FADE, cx));
        assert!(cx.update(|window, cx| fading_out(window, cx)));

        cx.update(|window, cx| fade_in(window, FADE, cx));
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

    /// The opacity the box was painted at in the last frame.
    fn painted_alpha(cx: &mut VisualTestContext) -> f32 {
        cx.update(|window, cx| {
            let accent = crate::theme::palette(cx).accent;
            window
                .painted_quads()
                .iter()
                .filter_map(|quad| quad.background.as_solid())
                .find(|colour| colour.h == accent.h && colour.s == accent.s)
                .map(|colour| colour.a)
                .expect("the box is painted")
        })
    }

    #[gpui::test]
    fn a_window_that_fades_in_is_transparent_in_its_first_frame(cx: &mut TestAppContext) {
        let (_, _, cx) = open(FADE, cx);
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
        cx.executor().advance_clock(FADE * 10);
        draw(cx);
        assert_eq!(painted_alpha(cx), 0.0);

        // The window is shown a long time after it was built.
        cx.update(|window, cx| fade_in(window, FADE, cx));
        draw(cx);
        assert_eq!(
            alpha(cx),
            0.0,
            "the delay before the fade-in used up the fade"
        );
        cx.executor().advance_clock(FADE / 2);
        draw(cx);
        let midway = alpha(cx);
        assert!(midway > 0.5 && midway < 1.0, "{midway}");
    }

    #[gpui::test]
    fn the_fade_in_follows_the_clock_and_ends_opaque(cx: &mut TestAppContext) {
        let (_, _, cx) = open(FADE, cx);
        cx.executor().advance_clock(FADE / 2);
        draw(cx);
        let midway = painted_alpha(cx);
        assert!(
            midway > 0.5 && midway < 1.0,
            "an ease-out is past the middle at half time: {midway}"
        );
        cx.executor().advance_clock(FADE);
        draw(cx);
        assert_eq!(painted_alpha(cx), 1.0);
        assert_eq!(alpha(cx), 1.0);
    }

    #[gpui::test]
    fn a_running_fade_asks_for_the_next_frame_and_a_finished_one_does_not(cx: &mut TestAppContext) {
        let (_, _, cx) = open(FADE, cx);
        let running = cx.update(|window, cx| window.simulate_next_frame(cx));
        assert!(running > 0, "the fade requested no frame");
        cx.executor().advance_clock(FADE * 2);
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
        let (_, _, cx) = open(FADE, cx);
        cx.executor().advance_clock(FADE / 2);
        draw(cx);
        let midway = alpha(cx);
        cx.update(|window, cx| fade_out(window, FADE, cx));
        draw(cx);
        assert_eq!(alpha(cx), midway, "the fade-out did not jump");
        cx.executor().advance_clock(FADE * 2);
        draw(cx);
        assert_eq!(alpha(cx), 0.0);
        assert_eq!(painted_alpha(cx), 0.0);
    }

    #[gpui::test]
    fn a_fade_in_after_a_fade_out_turns_around_from_the_current_alpha(cx: &mut TestAppContext) {
        let (_, _, cx) = open(Duration::ZERO, cx);
        cx.update(|window, cx| fade_out(window, FADE, cx));
        draw(cx);
        cx.executor().advance_clock(FADE / 2);
        draw(cx);
        let midway = alpha(cx);
        assert!(midway < 1.0 && midway > 0.0);
        cx.update(|window, cx| fade_in(window, FADE, cx));
        draw(cx);
        assert_eq!(alpha(cx), midway, "the fade-in did not jump");
        cx.executor().advance_clock(FADE * 2);
        draw(cx);
        assert_eq!(alpha(cx), 1.0);
    }

    #[gpui::test]
    fn a_fade_out_takes_the_focus_and_the_clicks_of_the_window(cx: &mut TestAppContext) {
        let (clicks, focus, cx) = open(Duration::ZERO, cx);
        cx.update(|window, cx| window.focus(&focus, cx));
        cx.simulate_click(point(px(10.), px(10.)), gpui::Modifiers::none());
        assert_eq!(clicks.get(), 1, "the box takes clicks before the fade-out");

        cx.update(|window, cx| fade_out(window, FADE, cx));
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
        let (_, _, cx) = open(FADE, cx);
        assert!(cx.update(|_, cx| !cx.global::<Fades>().map.is_empty()));
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        assert!(cx.cx.update(|cx| cx.global::<Fades>().map.is_empty()));
    }

    #[gpui::test]
    fn reduce_motion_makes_the_duration_zero(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert_eq!(crate::motion::duration(FADE, cx), FADE);
            crate::theme::Theme::set_reduce_motion(true, cx);
            assert_eq!(crate::motion::duration(FADE, cx), Duration::ZERO);
        });
    }
}
