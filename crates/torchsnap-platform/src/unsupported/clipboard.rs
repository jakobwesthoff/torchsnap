// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use crate::{Clipboard, PlatformError, PlatformResult};

use super::Unsupported;

impl Clipboard for Unsupported {
    fn write_text(&self, _text: &str) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Clipboard::write_text",
        })
    }

    fn has_type(&self, _type_name: &str) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "Clipboard::has_type",
        })
    }
}
