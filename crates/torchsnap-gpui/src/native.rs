// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AppKit calls GPUI has no API for: hiding, showing and moving a window
//! after creation, the cursor position, and the screens' work areas. All of
//! them run on the main thread, which GPUI's foreground executor is.

use gpui::Window;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSEvent, NSScreen, NSView, NSWindow, NSWindowButton};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

use crate::placement::{Rect, Screen};

/// The `NSWindow` behind a GPUI window. GPUI's raw handle carries its
/// `NSView`; the window comes from the view.
pub fn ns_window(window: &Window) -> Option<Retained<NSWindow>> {
    // `Window` has an inherent `window_handle` returning GPUI's own handle,
    // so the trait method is called by path.
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the pointer is GPUI's live `GPUIView`, an `NSView` subclass,
    // and the handle borrow keeps the window alive for this call.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
}

/// Turns GPUI's popup panel into the launcher's: no window shadow (the
/// card draws its own inside the transparent window), no titlebar buttons,
/// and no automatic hiding when the app deactivates, since the launcher
/// hides itself on focus loss.
pub fn prepare_panel(window: &NSWindow) {
    window.setHasShadow(false);
    window.setHidesOnDeactivate(false);
    for button in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        if let Some(button) = window.standardWindowButton(button) {
            button.setHidden(true);
        }
    }
}

pub fn set_frame(window: &NSWindow, frame: Rect) {
    window.setFrame_display(
        NSRect::new(
            NSPoint::new(frame.x, frame.y),
            NSSize::new(frame.width, frame.height),
        ),
        true,
    );
}

/// Shows the panel and makes it key. The panel is non-activating, so the
/// frontmost app stays frontmost.
pub fn show(window: &NSWindow) {
    window.makeKeyAndOrderFront(None);
}

/// Removes the panel from screen. GPUI keeps the window and its views.
pub fn hide(window: &NSWindow) {
    window.orderOut(None);
}

/// The cursor in AppKit's global coordinates.
pub fn cursor() -> (f64, f64) {
    let location = NSEvent::mouseLocation();
    (location.x, location.y)
}

/// Pixels per point of the screen with the key window (or the primary
/// one), for picking image sizes before a window exists.
pub fn main_screen_scale() -> f64 {
    let mtm = MainThreadMarker::new().expect("screens are read on the main thread");
    NSScreen::mainScreen(mtm).map_or(2.0, |screen| screen.backingScaleFactor())
}

/// Every screen with its frame and work area, the primary one first.
pub fn screens() -> Vec<Screen> {
    let mtm = MainThreadMarker::new().expect("screens are read on the main thread");
    let to_rect = |rect: NSRect| {
        Rect::new(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        )
    };
    NSScreen::screens(mtm)
        .into_iter()
        .map(|screen| Screen {
            frame: to_rect(screen.frame()),
            work_area: to_rect(screen.visibleFrame()),
        })
        .collect()
}
