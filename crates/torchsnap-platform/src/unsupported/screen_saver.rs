// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{PlatformError, PlatformResult, ScreenSaver};

use super::Unsupported;

impl ScreenSaver for Unsupported {
    fn start(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "ScreenSaver::start",
        })
    }
}
