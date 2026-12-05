// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the registry brings a window to the screen: where it goes, which
//! AppKit calls shape it, and whether the app activates.
//!
//! Auxiliary windows centre on the display under the cursor and activate
//! the app. The launcher is a panel: it becomes key without activating
//! the app, so the app the user came from stays active (ADR 0072).

use gpui::{
    App, Bounds, DisplayId, Pixels, Point, Size, Window, WindowBounds, WindowOptions, point, px,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use torchsnap_core::error::Chain;
use torchsnap_platform::{MainThreadPlatform, Rect, Screen};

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

/// The screen a panel goes to: the one under the cursor, or the primary
/// one (AppKit lists it first) when the cursor is on none.
pub fn panel_screen(platform: &MainThreadPlatform) -> Option<Screen> {
    platform
        .window
        .cursor_display()
        .or_else(|| platform.window.screens().first().copied())
}

// =========================================================
// AppKit calls
// =========================================================

/// The window's AppKit handle. GPUI's test windows have none, so a test
/// gets a stand-in the recording fake ignores.
pub fn window_handle(window: &Window) -> Option<RawWindowHandle> {
    let handle = HasWindowHandle::window_handle(window)
        .ok()
        .map(|handle| handle.as_raw());
    #[cfg(test)]
    let handle = handle.or_else(|| {
        Some(RawWindowHandle::AppKit(
            raw_window_handle::AppKitWindowHandle::new(std::ptr::NonNull::dangling()),
        ))
    });
    handle
}

/// Runs `call` with the window's handle, logging a refusal. Windows
/// open without the call when no platform services are installed.
fn native(
    window: &Window,
    platform: Option<&MainThreadPlatform>,
    call: impl FnOnce(&MainThreadPlatform, RawWindowHandle) -> torchsnap_platform::PlatformResult<()>,
) -> bool {
    let (Some(platform), Some(handle)) = (platform, window_handle(window)) else {
        return false;
    };
    call_native(platform, handle, call)
}

/// [`native`] for a caller that already holds the handle, such as one
/// that runs the call outside the update the handle came from.
pub fn call_native(
    platform: &MainThreadPlatform,
    handle: RawWindowHandle,
    call: impl FnOnce(&MainThreadPlatform, RawWindowHandle) -> torchsnap_platform::PlatformResult<()>,
) -> bool {
    match call(platform, handle) {
        Ok(()) => true,
        Err(error) => {
            log::warn!("{}", Chain(&error));
            false
        }
    }
}

/// A titled window follows the user between Spaces and may take its own
/// Space in full screen.
pub fn prepare_auxiliary(window: &Window, platform: Option<&MainThreadPlatform>) {
    native(window, platform, |platform, handle| {
        platform.window.set_collection_behavior(handle)
    });
}

/// Makes the window a borderless pop-up, before its first frame.
pub fn prepare_panel(window: &Window, platform: Option<&MainThreadPlatform>) {
    native(window, platform, |platform, handle| {
        platform.window.prepare_panel(handle)
    });
}

pub fn set_close_enabled(window: &Window, platform: Option<&MainThreadPlatform>, enabled: bool) {
    native(window, platform, |platform, handle| {
        platform.window.set_close_enabled(handle, enabled)
    });
}

/// Puts a panel at `frame`. Returns whether AppKit accepted it.
pub fn place_panel(platform: &MainThreadPlatform, handle: RawWindowHandle, frame: Rect) -> bool {
    call_native(platform, handle, |platform, handle| {
        platform.window.set_frame(handle, frame)
    })
}

/// Orders a panel front as the key window without activating the app.
/// Returns whether AppKit accepted it.
pub fn order_panel_front(platform: &MainThreadPlatform, handle: RawWindowHandle) -> bool {
    call_native(platform, handle, |platform, handle| {
        platform.window.show_without_activation(handle)
    })
}

/// Puts a panel at `frame` and orders it front as the key window without
/// activating the app. Returns whether it is shown.
pub fn show_panel(window: &Window, platform: Option<&MainThreadPlatform>, frame: Rect) -> bool {
    let (Some(platform), Some(handle)) = (platform, window_handle(window)) else {
        return false;
    };
    place_panel(platform, handle, frame) && order_panel_front(platform, handle)
}

// =========================================================
// Activation
// =========================================================

#[cfg(test)]
thread_local! {
    static ACTIVATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often the app was asked to activate on this thread, for tests of
/// windows that must never do so.
#[cfg(test)]
pub fn activations() -> usize {
    ACTIVATIONS.with(std::cell::Cell::get)
}

/// Activates the app. An Accessory app's titled window becomes key only
/// after this call (the windowing probe, section 1).
pub fn activate_app(cx: &App) {
    #[cfg(test)]
    ACTIVATIONS.with(|count| count.set(count.get() + 1));
    cx.activate(true);
}

#[cfg(test)]
mod tests {
    use gpui::size;

    use super::*;

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    /// A 1512x982 laptop screen with a 33 pt menu bar, and an external
    /// 2560x1440 screen to its right whose bottom edges line up.
    fn two_screens() -> torchsnap_platform::fake::Fake {
        let fake = torchsnap_platform::fake::Fake::new();
        fake.state().screens = vec![
            Screen {
                frame: Rect::new(0.0, 0.0, 1512.0, 982.0),
                work_area: Rect::new(0.0, 0.0, 1512.0, 949.0),
                scale: 2.0,
                display_id: 1,
            },
            Screen {
                frame: Rect::new(1512.0, 0.0, 2560.0, 1440.0),
                work_area: Rect::new(1512.0, 70.0, 2560.0, 1345.0),
                scale: 1.0,
                display_id: 2,
            },
        ];
        fake
    }

    fn panel_screen_with_cursor(cursor: (f64, f64)) -> Option<u32> {
        let fake = two_screens();
        fake.state().cursor = cursor;
        panel_screen(&fake.main_thread()).map(|screen| screen.display_id)
    }

    #[test]
    fn a_panel_goes_to_the_screen_under_the_cursor() {
        assert_eq!(panel_screen_with_cursor((2000.0, 500.0)), Some(2));
        assert_eq!(panel_screen_with_cursor((100.0, 900.0)), Some(1));
    }

    #[test]
    fn the_border_between_screens_belongs_to_the_right_one() {
        assert_eq!(panel_screen_with_cursor((1512.0, 10.0)), Some(2));
    }

    #[test]
    fn a_panel_falls_back_to_the_primary_screen() {
        assert_eq!(panel_screen_with_cursor((-50.0, -50.0)), Some(1));
        let fake = torchsnap_platform::fake::Fake::new();
        fake.state().screens.clear();
        assert_eq!(panel_screen(&fake.main_thread()), None);
    }

    #[test]
    fn centred_origin_puts_the_window_in_the_middle_of_the_visible_area() {
        let origin = centred_origin(bounds(0., 25., 1440., 875.), size(px(720.), px(520.)));
        assert_eq!((origin.x, origin.y), (px(360.), px(25. + 177.5)));
    }

    #[test]
    fn centred_origin_follows_a_display_that_does_not_start_at_zero() {
        let origin = centred_origin(bounds(1440., 0., 1920., 1080.), size(px(600.), px(400.)));
        assert_eq!((origin.x, origin.y), (px(1440. + 660.), px(340.)));
    }

    #[test]
    fn centred_origin_never_leaves_the_visible_area() {
        let origin = centred_origin(bounds(10., 20., 500., 300.), size(px(900.), px(700.)));
        assert_eq!((origin.x, origin.y), (px(10.), px(20.)));
    }
}
