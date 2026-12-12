// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{DownloadOrigin, Downloads, PlatformError, PlatformResult};

use super::Unsupported;

impl Downloads for Unsupported {
    fn origin(&self, _file: &Path) -> PlatformResult<Option<DownloadOrigin>> {
        Err(PlatformError::Unsupported {
            operation: "Downloads::origin",
        })
    }
}
