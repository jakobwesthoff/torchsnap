// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformResult, SettingsDiscovery, SettingsPane};

use super::Fake;

impl SettingsDiscovery for Fake {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        self.record("SettingsDiscovery::panes", "")?;
        Ok(self.state().settings_panes.clone())
    }
}
