// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{DarkMode, PlatformResult};

use super::Fake;

// `toggle` is the trait's own, so a test sees the read and the write it
// makes of the setting.
impl DarkMode for Fake {
    fn is_enabled(&self) -> PlatformResult<bool> {
        self.record("DarkMode::is_enabled", "")?;
        Ok(self.state().dark_mode)
    }

    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        self.record("DarkMode::set_enabled", enabled)?;
        self.state().dark_mode = enabled;
        Ok(())
    }
}
