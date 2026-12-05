// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{Icons, PlatformError, PlatformResult};

use super::Fake;

impl Icons for Fake {
    fn file_icon_png(&self, path: &Path, size: u32) -> PlatformResult<Vec<u8>> {
        self.record("Icons::file_icon_png", format!("{} {size}", path.display()))?;
        self.state()
            .file_icons
            .get(path)
            .cloned()
            .ok_or_else(|| PlatformError::failed("Icons::file_icon_png", "no icon set"))
    }
}
