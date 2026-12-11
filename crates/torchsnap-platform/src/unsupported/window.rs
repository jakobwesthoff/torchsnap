// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{
    AppActivation, AuxiliaryWindow, PlatformError, PlatformResult, RawWindowHandle, Screen, Screens,
};

use super::Unsupported;

impl Screens for Unsupported {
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

impl AuxiliaryWindow for Unsupported {
    fn set_collection_behavior(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "AuxiliaryWindow::set_collection_behavior",
        })
    }
    fn set_close_enabled(&self, _window: RawWindowHandle, _enabled: bool) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "AuxiliaryWindow::set_close_enabled",
        })
    }
}

/// No activation state: every call is the trait's no-op.
impl AppActivation for Unsupported {}
