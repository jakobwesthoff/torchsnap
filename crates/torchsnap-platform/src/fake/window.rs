// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{AppActivation, AuxiliaryWindow, PlatformResult, RawWindowHandle, Screen, Screens};

use super::Fake;

impl Screens for Fake {
    fn screens(&self) -> Vec<Screen> {
        self.state().screens.clone()
    }
    fn cursor(&self) -> (f64, f64) {
        self.state().cursor
    }
    fn main_screen_scale(&self) -> f64 {
        self.state().scale
    }
}

// The handle only identifies the window to AppKit; the fake records the
// call and leaves the handle out of the log.
impl AuxiliaryWindow for Fake {
    fn set_collection_behavior(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("AuxiliaryWindow::set_collection_behavior", "")
    }
    fn set_close_enabled(&self, _window: RawWindowHandle, enabled: bool) -> PlatformResult<()> {
        self.record("AuxiliaryWindow::set_close_enabled", enabled)
    }
    fn handle_of(
        &self,
        window: &dyn raw_window_handle::HasWindowHandle,
    ) -> Option<RawWindowHandle> {
        stand_in_handle(window)
    }
}

impl AppActivation for Fake {
    fn deactivate_app(&self) {
        self.record_infallible("AppActivation::deactivate_app", "");
    }
    fn app_is_active(&self) -> bool {
        self.state().app_active
    }
    fn set_regular_activation(&self, regular: bool) {
        self.record_infallible("AppActivation::set_regular_activation", regular);
    }
}

/// The window's own handle, or a stand-in the fake ignores. GPUI's test
/// windows have no handle, and the window calls are skipped without one,
/// so the fake hands every window a handle.
pub(super) fn stand_in_handle(
    window: &dyn raw_window_handle::HasWindowHandle,
) -> Option<RawWindowHandle> {
    crate::raw_handle_of(window).or_else(|| {
        Some(RawWindowHandle::AppKit(
            raw_window_handle::AppKitWindowHandle::new(std::ptr::NonNull::dangling()),
        ))
    })
}
