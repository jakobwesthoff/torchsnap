// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, Scripts};

use super::Unsupported;

impl Scripts for Unsupported {
    fn run_apple_script(&self, _script: &str) -> PlatformResult<String> {
        Err(PlatformError::Unsupported {
            operation: "Scripts::run_apple_script",
        })
    }
}
