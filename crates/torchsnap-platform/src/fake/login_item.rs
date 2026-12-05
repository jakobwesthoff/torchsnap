// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{LoginItem, PlatformResult};

use super::Fake;

impl LoginItem for Fake {
    fn is_enabled(&self) -> PlatformResult<bool> {
        self.record("LoginItem::is_enabled", "")?;
        Ok(self.state().login_enabled)
    }
    fn set_enabled(&self, enabled: bool) -> PlatformResult<()> {
        self.record("LoginItem::set_enabled", enabled)?;
        self.state().login_enabled = enabled;
        Ok(())
    }
}
