// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, Tray, TrayMenuItem};

use super::Unsupported;

impl Tray for Unsupported {
    fn show(&self, _icon_png: &[u8], _menu: Vec<TrayMenuItem>) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Tray::show",
        })
    }
    fn set_label(&self, _id: &str, _label: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Tray::set_label",
        })
    }
    fn set_visible(&self, _id: &str, _visible: bool) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Tray::set_visible",
        })
    }
    fn id(&self) -> Option<String> {
        None
    }
}
