// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use crate::{BundleInstaller, PlatformError, PlatformResult};

use super::Unsupported;

impl BundleInstaller for Unsupported {
    fn locate(&self) -> PlatformResult<PathBuf> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::locate",
        })
    }
    fn install(&self, _staged: &Path, _target: &Path) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::install",
        })
    }
    fn relaunch(&self, _bundle: &Path) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::relaunch",
        })
    }
}
