// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AppKit calls GPUI has no API for on the titled auxiliary windows, and
//! the lookup of the `NSWindow` behind a GPUI window that every window
//! call here and in `overlay` starts with. All of them run on the main
//! thread, which GPUI's foreground executor is.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior};

use crate::{AuxiliaryWindow, PlatformError, PlatformResult, RawWindowHandle};

/// Holds the marker only as proof that it is built on the main thread.
pub struct MacAuxiliaryWindow {
    _mtm: MainThreadMarker,
}

impl MacAuxiliaryWindow {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { _mtm: mtm }
    }
}

/// The `NSWindow` behind a GPUI window's AppKit handle.
pub(super) fn ns_window(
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
    // which lives as long as the window, and the traits run on the main
    // thread, where AppKit objects may be touched.
    let view: &NSView = unsafe { appkit.ns_view.cast::<NSView>().as_ref() };
    view.window()
        .ok_or_else(|| PlatformError::failed(operation, "the view has no window"))
}

impl AuxiliaryWindow for MacAuxiliaryWindow {
    fn set_collection_behavior(&self, window: RawWindowHandle) -> PlatformResult<()> {
        let window = ns_window(window, "AuxiliaryWindow::set_collection_behavior")?;
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenPrimary,
        );
        Ok(())
    }

    fn set_close_enabled(&self, window: RawWindowHandle, enabled: bool) -> PlatformResult<()> {
        let window = ns_window(window, "AuxiliaryWindow::set_close_enabled")?;
        if let Some(button) = window.standardWindowButton(NSWindowButton::CloseButton) {
            button.setEnabled(enabled);
        }
        Ok(())
    }
}
