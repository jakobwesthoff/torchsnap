// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{NativeWindow, PlatformError, PlatformResult, RawWindowHandle, Rect, Screen};

use super::Unsupported;

impl NativeWindow for Unsupported {
    fn prepare_panel(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "NativeWindow::prepare_panel",
        })
    }
    fn set_frame(&self, _window: RawWindowHandle, _frame: Rect) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "NativeWindow::set_frame",
        })
    }
    fn show_without_activation(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "NativeWindow::show_without_activation",
        })
    }
    fn set_collection_behavior(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "NativeWindow::set_collection_behavior",
        })
    }
    fn set_close_enabled(&self, _window: RawWindowHandle, _enabled: bool) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "NativeWindow::set_close_enabled",
        })
    }
    fn screens(&self) -> Vec<Screen> {
        Vec::new()
    }
    fn cursor(&self) -> (f64, f64) {
        (0.0, 0.0)
    }
    fn main_screen_scale(&self) -> f64 {
        1.0
    }
}
