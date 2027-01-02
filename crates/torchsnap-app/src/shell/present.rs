// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the registry brings a window to the screen: where it goes, which
//! platform calls shape it, and whether the app activates.
//!
//! Auxiliary windows centre on the display under the cursor and activate
//! the app. The launcher is a panel: the platform's `OverlayWindow`
//! decides how it opens and shows, and on macOS it becomes key without
//! activating the app, so the app the user came from stays active
//! (ADR 0011).

use gpui::{
    App, Bounds, DisplayId, Pixels, Point, Size, Window, WindowBounds, WindowOptions, point, px,
};
use raw_window_handle::RawWindowHandle;
use torchsnap_base::error::Chain;
use torchsnap_platform::{MainThreadPlatform, Screen};

use super::surface::Surface;

/// The size a window gets when its options name none.
const FALLBACK_SIZE: Size<Pixels> = Size {
    width: px(800.),
    height: px(600.),
};

// =========================================================
// Centring on the cursor's display
// =========================================================

/// The origin that centres a window of `size` in `visible`, kept inside
/// `visible` when the window is larger than it.
pub fn centred_origin(visible: Bounds<Pixels>, size: Size<Pixels>) -> Point<Pixels> {
    let slack_x = (visible.size.width - size.width).max(px(0.));
    let slack_y = (visible.size.height - size.height).max(px(0.));
    point(
        visible.origin.x + slack_x / 2.,
        visible.origin.y + slack_y / 2.,
    )
}

/// Points `options` at the display `screen` names and centres the window
/// in that display's visible area. Without a screen the options stay as
/// they are and GPUI opens the window on the primary display.
pub fn centre_on(options: &mut WindowOptions, screen: Option<Screen>, cx: &App) {
    let Some(screen) = screen else {
        return;
    };
    let display_id = DisplayId::new(u64::from(screen.display_id));
    options.display_id = Some(display_id);
    let Some(display) = cx.find_display(display_id) else {
        return;
    };
    let window_size = match options.window_bounds {
        Some(WindowBounds::Windowed(bounds)) => bounds.size,
        _ => FALLBACK_SIZE,
    };
    let visible = display.visible_bounds();
    let window_size = window_size.min(&visible.size);
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::new(
        centred_origin(visible, window_size),
        window_size,
    )));
}

// =========================================================
// Platform window calls
// =========================================================

/// Runs `call` with the auxiliary window's handle, logging a refusal.
/// Windows open without the call when no platform services are installed.
fn auxiliary(
    window: &Window,
    platform: Option<&MainThreadPlatform>,
    call: impl FnOnce(&MainThreadPlatform, RawWindowHandle) -> torchsnap_platform::PlatformResult<()>,
) -> bool {
    let Some(platform) = platform else {
        return false;
    };
    let Some(handle) = platform.auxiliary_window.handle_of(window) else {
        return false;
    };
    call_native(platform, handle, call)
}

/// Runs `call` with a handle the caller already holds, logging a refusal,
/// for a caller that runs the call outside the update the handle came
/// from. Returns whether the platform accepted it.
pub fn call_native(
    platform: &MainThreadPlatform,
    handle: RawWindowHandle,
    call: impl FnOnce(&MainThreadPlatform, RawWindowHandle) -> torchsnap_platform::PlatformResult<()>,
) -> bool {
    match call(platform, handle) {
        Ok(()) => true,
        Err(error) => {
            log::warn!(reason:% = Chain(&error); "Could not call the native window: {}", Chain(&error));
            false
        }
    }
}

/// A titled window follows the user between Spaces and may take its own
/// Space in full screen.
pub fn prepare_auxiliary(window: &Window, platform: Option<&MainThreadPlatform>) {
    auxiliary(window, platform, |platform, handle| {
        platform.auxiliary_window.set_collection_behavior(handle)
    });
}

/// Lets the overlay shape the launcher window before its first frame.
pub fn prepare_overlay(window: &Window, platform: Option<&MainThreadPlatform>) {
    let Some(platform) = platform else {
        return;
    };
    let Some(handle) = platform.overlay.handle_of(window) else {
        return;
    };
    call_native(platform, handle, |platform, handle| {
        platform.overlay.prepare(handle)
    });
}

pub fn set_close_enabled(window: &Window, platform: Option<&MainThreadPlatform>, enabled: bool) {
    auxiliary(window, platform, |platform, handle| {
        platform.auxiliary_window.set_close_enabled(handle, enabled)
    });
}

// =========================================================
// Activation
// =========================================================

/// Activates the app. An Accessory app's titled window becomes key only
/// after this call.
pub fn activate_app(cx: &App) {
    Surface::of(cx).activate(cx);
}

#[cfg(test)]
#[path = "present_tests.rs"]
mod tests;
