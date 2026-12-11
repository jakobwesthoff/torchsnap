// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The tray on Linux. There is none: Settings and Quit are launcher
//! commands there. The calls succeed instead of logging a refusal at every
//! start.

use crate::{PlatformResult, Tray, TrayMenuItem};

pub struct LinuxTray;

impl Tray for LinuxTray {
    fn show(&self, _icon_png: &[u8], _menu: Vec<TrayMenuItem>) -> PlatformResult<()> {
        Ok(())
    }

    fn set_label(&self, _id: &str, _label: &str) -> PlatformResult<()> {
        Ok(())
    }

    fn set_visible(&self, _id: &str, _visible: bool) -> PlatformResult<()> {
        Ok(())
    }

    fn id(&self) -> Option<String> {
        None
    }
}

#[cfg(test)]
#[path = "tray_tests.rs"]
mod tests;
