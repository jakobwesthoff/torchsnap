// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The launcher as a borderless pop-up that AppKit places on the screen
//! under the cursor and makes key without activating the app, so the app
//! the user came from stays active (ADR 0011).

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSWindowAnimationBehavior, NSWindowButton};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::screens::MacScreens;
use super::window::ns_window;
use crate::{
    OverlayCreation, OverlayWindow, Placed, PlatformResult, RawWindowHandle, Rect, Screens,
};

pub struct MacPanelOverlay {
    mtm: MainThreadMarker,
}

impl MacPanelOverlay {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }
}

impl OverlayWindow for MacPanelOverlay {
    fn creation(&self) -> OverlayCreation {
        OverlayCreation::Popup
    }

    /// The work area of the screen under the cursor, or of the primary
    /// screen when the cursor is on none. AppKit knows every screen, so
    /// the display GPUI reports for the window plays no part.
    fn work_area(&self, _display: Option<Rect>) -> Option<Rect> {
        MacScreens::new(self.mtm)
            .cursor_display_or_primary()
            .map(|screen| screen.work_area)
    }

    /// No shadow, as the card draws its own; no AppKit animation; stays on
    /// deactivation; no traffic lights.
    fn prepare(&self, window: RawWindowHandle) -> PlatformResult<()> {
        let window = ns_window(window, "OverlayWindow::prepare")?;
        window.setHasShadow(false);
        // AppKit's default animation fades a closed window out over about
        // 170 ms. The launcher is closed on every hide (ADR 0002), so it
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

    /// Moves and sizes the window in global coordinates (points, origin
    /// bottom left of the primary screen).
    fn place(&self, window: RawWindowHandle, frame: Rect) -> PlatformResult<Placed> {
        let window = ns_window(window, "OverlayWindow::place")?;
        window.setFrame_display(
            NSRect::new(
                NSPoint::new(frame.x, frame.y),
                NSSize::new(frame.width, frame.height),
            ),
            true,
        );
        Ok(Placed::Done)
    }

    /// Orders the window front and makes it key without activating the
    /// app. A hidden app (Cmd+H, or another app's Hide Others) shows none
    /// of its windows, so the app is unhidden first, which does not
    /// activate it either.
    fn show(&self, window: RawWindowHandle) -> PlatformResult<()> {
        NSApplication::sharedApplication(self.mtm).unhideWithoutActivation();
        let window = ns_window(window, "OverlayWindow::show")?;
        window.makeKeyAndOrderFront(None);
        Ok(())
    }
}
