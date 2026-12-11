// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use crate::{IconImage, Icons, PlatformError, PlatformResult};

use super::Fake;

impl Icons for Fake {
    fn file_icon(&self, path: &Path, size: u32) -> PlatformResult<IconImage> {
        self.record("Icons::file_icon", format!("{} {size}", path.display()))?;
        self.state()
            .file_icons
            .get(path)
            .cloned()
            .ok_or_else(|| PlatformError::failed("Icons::file_icon", "no icon set"))
    }

    fn icon_theme(&self) -> Option<String> {
        self.state().icon_theme.clone()
    }
}
