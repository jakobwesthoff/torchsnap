// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{AppLauncher, OpenLimit, PlatformResult};

use super::Fake;

// The fake answers at once, so no limit is ever reached.
impl AppLauncher for Fake {
    fn launch(&self, app: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        self.record("AppLauncher::launch", app.display())
    }
}
