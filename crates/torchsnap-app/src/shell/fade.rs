// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs the fade of a window that declares one (`WindowSpec::FADE`): the
//! registry calls [`opened`] and [`shown`], the window's owner calls
//! [`close_faded`] instead of closing it.
//!
//! Only transparent, borderless panels fit, see `torchsnap_ui::motion`.
//! Reduce motion turns every duration to zero, which makes the window
//! open and close exactly as one without a fade.

use std::time::Duration;

use gpui::{AnyWindowHandle, App, Window, WindowHandle};
use torchsnap_ui::motion;

use super::registry;
use super::spec::{WindowId, WindowSpec};

/// Makes a window being built transparent, so no frame before it is on
/// screen shows it. Under Reduce motion it stays opaque.
pub(super) fn opened<W: WindowSpec>(window: &mut Window, cx: &mut App) {
    let Some(fade) = W::FADE else {
        return;
    };
    if !motion::duration(fade.fade_in, cx).is_zero() {
        motion::hidden(window, cx);
    }
}

/// Starts the fade-in of a window that was just shown and returns how long
/// it runs, `None` when there is none. It starts here and not while the
/// window is built: creating and ordering front take about 30 ms, which the
/// fade would otherwise spend out of sight.
pub(super) fn shown<W: WindowSpec>(handle: WindowHandle<W>, cx: &mut App) -> Option<Duration> {
    let fade = W::FADE?;
    let duration = motion::duration(fade.fade_in, cx);
    if duration.is_zero() {
        return None;
    }
    torchsnap_ui::released::ignore_released(
        handle.update(cx, |_, window, cx| motion::fade_in(window, duration, cx)),
    );
    Some(duration)
}

/// Closes the window `id` in the one order there is: it takes no input from
/// now on, shows what it still has to show (`WindowSpec::before_fade_out`),
/// fades out and is removed. Opening it again meanwhile removes it at once.
/// A window without a fade, or under Reduce motion, closes at once.
pub fn close_faded(id: WindowId, cx: &mut App) {
    let Some(handle) = registry::open_handle(id, cx) else {
        return;
    };
    let Some(duration) = fade_out_duration(id, cx) else {
        registry::force_close(id, cx);
        return;
    };
    let wait = registry::before_fade_out(id, handle, cx);
    // Ends the input inside the window. The system still sends it keys and
    // clicks until the window is removed; to pass them on to the app below
    // belongs after `close_after`, where losing the focus no longer counts
    // as a dismiss.
    fade_out(handle, wait, duration, cx);
    registry::close_after(id, wait + duration, cx);
}

/// Whether [`close_faded`] fades the window `id` out, as opposed to
/// closing it at once.
pub fn fades_out(id: WindowId, cx: &mut App) -> bool {
    fade_out_duration(id, cx).is_some()
}

/// How long the window `id` fades out for. `None` for a window without a
/// fade and under Reduce motion.
fn fade_out_duration(id: WindowId, cx: &mut App) -> Option<Duration> {
    registry::fade_spec(id, cx)
        .map(|fade| motion::duration(fade.fade_out, cx))
        .filter(|duration| !duration.is_zero())
}

fn fade_out(handle: AnyWindowHandle, wait: Duration, duration: Duration, cx: &mut App) {
    torchsnap_ui::released::ignore_released(handle.update(cx, |_, window, cx| {
        motion::fade_out(window, wait, duration, cx)
    }));
}
