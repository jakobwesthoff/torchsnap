// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{DownloadOrigin, Downloads, PlatformResult};

use super::Fake;

impl Downloads for Fake {
    fn origin(&self, file: &Path) -> PlatformResult<Option<DownloadOrigin>> {
        self.record("Downloads::origin", file.display())?;
        Ok(self.state().download_origins.get(file).cloned())
    }
}
