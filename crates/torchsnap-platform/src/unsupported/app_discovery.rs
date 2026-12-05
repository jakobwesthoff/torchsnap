// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{AppDiscovery, DiscoveredApp, PlatformError, PlatformResult};

use super::Unsupported;

impl AppDiscovery for Unsupported {
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>> {
        Err(PlatformError::Unsupported {
            operation: "AppDiscovery::applications",
        })
    }
}
