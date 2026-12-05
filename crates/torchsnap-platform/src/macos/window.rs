// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AppKit calls GPUI has no API for: preparing, moving and showing a
//! window after creation, the cursor position, and the screens' work
//! areas. All of them run on the main thread, which GPUI's foreground
//! executor is.

use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSEvent, NSScreen, NSView, NSWindow,
    NSWindowAnimationBehavior, NSWindowButton, NSWindowCollectionBehavior,
};
use objc2_foundation::{NSNumber, NSPoint, NSRect, NSSize, ns_string};

use crate::{NativeWindow, PlatformError, PlatformResult, RawWindowHandle, Rect, Screen};

pub struct MacWindow {
    mtm: MainThreadMarker,
}

impl MacWindow {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

/// The `NSWindow` behind a GPUI window's AppKit handle.
fn ns_window(
    handle: RawWindowHandle,
    operation: &'static str,
) -> PlatformResult<Retained<NSWindow>> {
    let RawWindowHandle::AppKit(appkit) = handle else {
        return Err(PlatformError::failed(
            operation,
            "not an AppKit window handle",
        ));
    };
    // SAFETY: GPUI's AppKit handle points at the window's content view,
    // which lives as long as the window, and the trait runs on the main
    // thread, where AppKit objects may be touched.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
        .ok_or_else(|| PlatformError::failed(operation, "the view has no window"))
}

fn to_rect(rect: NSRect) -> Rect {
    Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

/// The CoreGraphics display id of `screen`, which AppKit keeps in the
/// device description under `NSScreenNumber`. 0 when AppKit omits it.
fn display_id(screen: &NSScreen) -> u32 {
    screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))
        .and_then(|value| value.downcast::<NSNumber>().ok())
        .map_or(0, |number| number.unsignedIntValue())
}

impl NativeWindow for MacWindow {
    fn prepare_panel(&self, window: RawWindowHandle) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::prepare_panel")?;
        window.setHasShadow(false);
        // AppKit's default animation fades a closed window out over about
        // 170 ms. The launcher is closed on every hide (ADR 0074), so it
        // would linger that long after each one.
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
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
        Ok(())
    }

    fn set_frame(&self, window: RawWindowHandle, frame: Rect) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::set_frame")?;
        window.setFrame_display(
            NSRect::new(
                NSPoint::new(frame.x, frame.y),
                NSSize::new(frame.width, frame.height),
            ),
            true,
        );
        Ok(())
    }

    fn show_without_activation(&self, window: RawWindowHandle) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::show_without_activation")?;
        window.makeKeyAndOrderFront(None);
        Ok(())
    }

    fn set_collection_behavior(&self, window: RawWindowHandle) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::set_collection_behavior")?;
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenPrimary,
        );
        Ok(())
    }

    fn set_close_enabled(&self, window: RawWindowHandle, enabled: bool) -> PlatformResult<()> {
        let window = ns_window(window, "NativeWindow::set_close_enabled")?;
        if let Some(button) = window.standardWindowButton(NSWindowButton::CloseButton) {
            button.setEnabled(enabled);
        }
        Ok(())
    }

    fn deactivate_app(&self) {
        let app = NSApplication::sharedApplication(self.mtm);
        // `deactivate` exists from macOS 14; asking an older system for it
        // raises an Objective-C exception.
        if app.respondsToSelector(sel!(deactivate)) {
            app.deactivate();
        }
    }

    fn unhide_app(&self) {
        NSApplication::sharedApplication(self.mtm).unhideWithoutActivation();
    }

    fn app_is_active(&self) -> bool {
        NSApplication::sharedApplication(self.mtm).isActive()
    }

    fn set_regular_activation(&self, regular: bool) {
        let policy = if regular {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        NSApplication::sharedApplication(self.mtm).setActivationPolicy(policy);
    }

    fn screens(&self) -> Vec<Screen> {
        NSScreen::screens(self.mtm)
            .into_iter()
            .map(|screen| Screen {
                frame: to_rect(screen.frame()),
                work_area: to_rect(screen.visibleFrame()),
                scale: screen.backingScaleFactor(),
                display_id: display_id(&screen),
            })
            .collect()
    }

    fn cursor(&self) -> (f64, f64) {
        let location = NSEvent::mouseLocation();
        (location.x, location.y)
    }

    fn main_screen_scale(&self) -> f64 {
        NSScreen::mainScreen(self.mtm).map_or(2.0, |screen| screen.backingScaleFactor())
    }
}
