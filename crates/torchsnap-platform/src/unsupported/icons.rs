// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{Icons, PlatformError, PlatformResult};

use super::Unsupported;

impl Icons for Unsupported {
    fn file_icon_png(&self, _path: &Path, _size: u32) -> PlatformResult<Vec<u8>> {
        Err(PlatformError::Unsupported {
            operation: "Icons::file_icon_png",
        })
    }
}
