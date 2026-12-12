// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{ClipboardOrigin, ContentOrigin, PlatformError, PlatformResult};

use super::Unsupported;

impl ClipboardOrigin for Unsupported {
    fn current(&self) -> PlatformResult<ContentOrigin> {
        Err(PlatformError::Unsupported {
            operation: "ClipboardOrigin::current",
        })
    }

    fn own_write_type(&self) -> Option<&'static str> {
        None
    }
}
