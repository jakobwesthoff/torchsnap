// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, SystemInfo};

use super::Unsupported;

impl SystemInfo for Unsupported {
    fn locale(&self) -> Option<String> {
        None
    }
    fn os_version(&self) -> PlatformResult<(u32, u32, u32)> {
        Err(PlatformError::Unsupported {
            operation: "SystemInfo::os_version",
        })
    }
}
