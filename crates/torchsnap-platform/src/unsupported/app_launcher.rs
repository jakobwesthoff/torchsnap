// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{AppLauncher, OpenLimit, PlatformError, PlatformResult};

use super::Unsupported;

impl AppLauncher for Unsupported {
    fn launch(&self, _app: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "AppLauncher::launch",
        })
    }
}
