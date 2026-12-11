// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{IconImage, Icons, PlatformError, PlatformResult};

use super::Unsupported;

impl Icons for Unsupported {
    fn file_icon(&self, _path: &Path, _size: u32) -> PlatformResult<IconImage> {
        Err(PlatformError::Unsupported {
            operation: "Icons::file_icon",
        })
    }
}
