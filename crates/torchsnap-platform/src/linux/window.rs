// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The titled windows (Settings, Welcome, the console) on Linux. Both
//! calls of [`AuxiliaryWindow`] have nothing to do here, so they succeed
//! instead of logging a refusal for every window that opens.

use crate::{AuxiliaryWindow, PlatformResult, RawWindowHandle};

pub struct LinuxAuxiliaryWindow;

impl AuxiliaryWindow for LinuxAuxiliaryWindow {
    fn set_collection_behavior(&self, _window: RawWindowHandle) -> PlatformResult<()> {
        // Spaces and full-screen Spaces are macOS concepts.
        Ok(())
    }

    fn set_close_enabled(&self, _window: RawWindowHandle, _enabled: bool) -> PlatformResult<()> {
        // The app routes every system close through `may_close`
        // (`close_through_the_registry`), so a window that must stay open
        // refuses a close by itself and needs no greyed-out button.
        Ok(())
    }
}

#[cfg(test)]
#[path = "window_tests.rs"]
mod tests;
