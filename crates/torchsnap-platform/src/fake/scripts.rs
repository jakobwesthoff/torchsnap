// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, Scripts};

use super::Fake;

impl Scripts for Fake {
    fn run_apple_script(&self, script: &str) -> PlatformResult<String> {
        self.record("Scripts::run_apple_script", script)?;
        self.state()
            .script_outputs
            .get(script)
            .cloned()
            .ok_or_else(|| {
                PlatformError::failed("Scripts::run_apple_script", "no output set for the script")
            })
    }
}
