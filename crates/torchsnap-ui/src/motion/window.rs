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
#[path = "window_tests.rs"]
mod tests;
