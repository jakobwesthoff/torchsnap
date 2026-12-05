// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformResult, SystemInfo};

use super::Fake;

impl SystemInfo for Fake {
    fn locale(&self) -> Option<String> {
        self.state().locale.clone()
    }
    fn os_version(&self) -> PlatformResult<(u32, u32, u32)> {
        self.record("SystemInfo::os_version", "")?;
        Ok(self.state().os_version)
    }
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
