// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{OpenLimit, Opener, PlatformError, PlatformResult};

use super::Unsupported;

impl Opener for Unsupported {
    fn open_url(&self, _url: &str, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Opener::open_url",
        })
    }
    fn open_path(&self, _path: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Opener::open_path",
        })
    }
    fn reveal_path(&self, _path: &Path, _limit: &OpenLimit) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "Opener::reveal_path",
        })
    }
}
