// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{KeyCapture, KeyCode, PlatformError, PlatformResult};

use super::Unsupported;

impl KeyCapture for Unsupported {
    fn begin(&self) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "KeyCapture::begin",
        })
    }
    fn end(&self) {}
    fn current_key(&self) -> Option<KeyCode> {
        None
    }
}
