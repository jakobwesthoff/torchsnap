// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{OpenLimit, PlatformError, PlatformResult, SettingsPane, SystemSettings};

use super::Unsupported;

impl SystemSettings for Unsupported {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        Err(PlatformError::Unsupported {
            operation: "SystemSettings::panes",
        })
    }

    fn open(&self, _pane: &SettingsPane, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "SystemSettings::open",
        })
    }
}
