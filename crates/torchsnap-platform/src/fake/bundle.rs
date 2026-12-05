// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use crate::{BundleInstaller, PlatformError, PlatformResult};

use super::Fake;

impl BundleInstaller for Fake {
    fn locate(&self) -> PlatformResult<PathBuf> {
        self.record("BundleInstaller::locate", "")?;
        self.state()
            .bundle_path
            .clone()
            .ok_or_else(|| PlatformError::failed("BundleInstaller::locate", "no bundle set"))
    }
    fn install(&self, staged: &Path, target: &Path) -> PlatformResult<()> {
        self.record(
            "BundleInstaller::install",
            format!("{} -> {}", staged.display(), target.display()),
        )
    }
    fn relaunch(&self, bundle: &Path) -> PlatformResult<()> {
        self.record("BundleInstaller::relaunch", bundle.display())
    }
}
