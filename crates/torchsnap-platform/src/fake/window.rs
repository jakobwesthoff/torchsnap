// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{NativeWindow, PlatformResult, RawWindowHandle, Rect, Screen};

use super::Fake;

// The handle only identifies the window to AppKit; the fake records the
// call and leaves the handle out of the log.
impl NativeWindow for Fake {
    fn prepare_panel(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("NativeWindow::prepare_panel", "")
    }
    fn set_frame(&self, _window: RawWindowHandle, frame: Rect) -> PlatformResult<()> {
        self.record("NativeWindow::set_frame", format!("{frame:?}"))
    }
    fn show_without_activation(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("NativeWindow::show_without_activation", "")
    }
    fn set_collection_behavior(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        self.record("NativeWindow::set_collection_behavior", "")
    }
    fn set_close_enabled(&self, _window: RawWindowHandle, enabled: bool) -> PlatformResult<()> {
        self.record("NativeWindow::set_close_enabled", enabled)
    }
    fn deactivate_app(&self) {
        self.record_infallible("NativeWindow::deactivate_app", "");
    }
    fn unhide_app(&self) {
        self.record_infallible("NativeWindow::unhide_app", "");
    }
    fn app_is_active(&self) -> bool {
        self.state().app_active
    }
    fn set_regular_activation(&self, regular: bool) {
        self.record_infallible("NativeWindow::set_regular_activation", regular);
    }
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
