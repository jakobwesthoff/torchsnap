// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{OpenLimit, PlatformResult, SettingsPane, SystemSettings};

use super::Fake;

impl SystemSettings for Fake {
    fn panes(&self) -> PlatformResult<Vec<SettingsPane>> {
        self.record("SystemSettings::panes", "")?;
        Ok(self.state().settings_panes.clone())
    }

    // The fake answers at once, so no limit is ever reached.
    fn open(&self, pane: &SettingsPane, _limit: &OpenLimit) -> PlatformResult<()> {
        self.record("SystemSettings::open", &pane.id)
    }
}
