// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{
    OverlayCreation, OverlayWindow, Placed, PlatformError, PlatformResult, RawWindowHandle, Rect,
};

use super::Unsupported;

// The window opens hidden as a pop-up and knows no work area, so the app
// closes it again before it would place or show it.
impl OverlayWindow for Unsupported {
    fn creation(&self) -> OverlayCreation {
        OverlayCreation::Popup
    }
    fn work_area(&self, _display: Option<Rect>) -> Option<Rect> {
        None
    }
    fn prepare(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "OverlayWindow::prepare",
        })
    }
    fn place(&self, _window: RawWindowHandle, _frame: Rect) -> PlatformResult<Placed> {
        Err(PlatformError::Unsupported {
            operation: "OverlayWindow::place",
        })
    }
    fn show(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "OverlayWindow::show",
        })
    }
}
