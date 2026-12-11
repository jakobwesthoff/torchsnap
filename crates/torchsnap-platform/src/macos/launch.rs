// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting an app bundle through `open(1)`, the command that opens a
//! bundle path, so LaunchServices starts the app or brings it forward.
//! The app gets launchd's environment, not Torchsnap's.

use std::path::Path;

use super::opener::{open_commands, run_open};
use crate::{AppLauncher, OpenLimit, PlatformResult};

pub struct MacLaunch;

impl AppLauncher for MacLaunch {
    fn launch(&self, app: &Path, limit: &OpenLimit) -> PlatformResult<()> {
        run_open("AppLauncher::launch", open_commands(app), limit)
    }
}

#[cfg(test)]
#[path = "launch_tests.rs"]
mod tests;
