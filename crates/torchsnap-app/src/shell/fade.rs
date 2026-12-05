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

/// Starts the fade-in of a window being built, so its first frame is
/// already transparent.
pub(super) fn opened<W: WindowSpec>(window: &mut Window, cx: &mut App) {
    if let Some(fade) = W::FADE {
        motion::fade_in(window, motion::duration(fade.fade_in, cx), cx);
    }
}

/// Turns the fade of a window that was closing back to a fade-in, from
/// the alpha it had reached.
pub(super) fn revived<W: WindowSpec>(handle: WindowHandle<W>, cx: &mut App) {
    let Some(fade) = W::FADE else {
        return;
    };
    let duration = motion::duration(fade.fade_in, cx);
    handle
        .update(cx, |_, window, cx| motion::fade_in(window, duration, cx))
        .ok();
}

/// Closes the window `id` after it fades out, then runs `on_closed`.
/// `on_closed` runs once however the window ends, and not at all when
/// the window is opened again before that. A window without a fade, or
/// under Reduce motion, closes at once.
pub fn close_faded(id: WindowId, on_closed: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let Some(handle) = registry::open_handle(id, cx) else {
        return;
    };
    let duration = registry::fade_spec(id, cx).map(|fade| motion::duration(fade.fade_out, cx));
    let Some(duration) = duration.filter(|duration| !duration.is_zero()) else {
        registry::force_close(id, cx);
        on_closed(cx);
        return;
    };
    fade_out(handle, duration, cx);
    registry::close_after(id, duration, on_closed, cx);
}

fn fade_out(handle: AnyWindowHandle, duration: std::time::Duration, cx: &mut App) {
    handle
        .update(cx, |_, window, cx| motion::fade_out(window, duration, cx))
        .ok();
}
