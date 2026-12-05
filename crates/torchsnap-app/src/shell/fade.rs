// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Runs the fade of a window that declares one (`WindowSpec::FADE`): the
//! registry calls [`opened`] and [`revived`], the window's owner calls
//! [`close_faded`] instead of closing it.
//!
//! Only transparent, borderless panels fit, see `torchsnap_ui::motion`.
//! Reduce motion turns every duration to zero, which makes the window
//! open and close exactly as one without a fade.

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

/// Starts the fade-in of a window that was just shown. It starts here and
/// not while the window is built: creating and ordering front take about
/// 30 ms, which the fade would otherwise spend out of sight.
pub(super) fn shown<W: WindowSpec>(handle: WindowHandle<W>, cx: &mut App) {
    let Some(fade) = W::FADE else {
        return;
    };
    let duration = motion::duration(fade.fade_in, cx);
    if duration.is_zero() {
        return;
    }
    torchsnap_ui::released::ignore_released(
        handle.update(cx, |_, window, cx| motion::fade_in(window, duration, cx)),
    );
}

/// Turns the fade of a window that was closing back to a fade-in, from
/// the alpha it had reached.
pub(super) fn revived<W: WindowSpec>(handle: WindowHandle<W>, cx: &mut App) {
    let Some(fade) = W::FADE else {
        return;
    };
    let duration = motion::duration(fade.fade_in, cx);
    torchsnap_ui::released::ignore_released(
        handle.update(cx, |_, window, cx| motion::fade_in(window, duration, cx)),
    );
}

/// Closes the window `id` after it fades out, unless it is opened again
/// before that. A window without a fade, or under Reduce motion, closes at
/// once.
pub fn close_faded(id: WindowId, cx: &mut App) {
    let Some(handle) = registry::open_handle(id, cx) else {
        return;
    };
    let Some(duration) = fade_out_duration(id, cx) else {
        registry::force_close(id, cx);
        return;
    };
    fade_out(handle, duration, cx);
    registry::close_after(id, duration, cx);
}

/// Whether [`close_faded`] fades the window `id` out, as opposed to
/// closing it at once.
pub fn fades_out(id: WindowId, cx: &mut App) -> bool {
    fade_out_duration(id, cx).is_some()
}

/// How long the window `id` fades out for. `None` for a window without a
/// fade and under Reduce motion.
fn fade_out_duration(id: WindowId, cx: &mut App) -> Option<std::time::Duration> {
    registry::fade_spec(id, cx)
        .map(|fade| motion::duration(fade.fade_out, cx))
        .filter(|duration| !duration.is_zero())
}

fn fade_out(handle: AnyWindowHandle, duration: std::time::Duration, cx: &mut App) {
    torchsnap_ui::released::ignore_released(
        handle.update(cx, |_, window, cx| motion::fade_out(window, duration, cx)),
    );
}
