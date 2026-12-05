// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{LoginItem, PlatformError, PlatformResult};

use super::Unsupported;

impl LoginItem for Unsupported {
    fn is_enabled(&self) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "LoginItem::is_enabled",
        })
    }
    fn set_enabled(&self, _enabled: bool) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "LoginItem::set_enabled",
        })
    }
}
