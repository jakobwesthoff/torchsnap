// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{AppDiscovery, DiscoveredApp, PlatformResult};

use super::Fake;

impl AppDiscovery for Fake {
    fn applications(&self) -> PlatformResult<Vec<DiscoveredApp>> {
        self.record("AppDiscovery::applications", "")?;
        Ok(self.state().apps.clone())
    }
}
