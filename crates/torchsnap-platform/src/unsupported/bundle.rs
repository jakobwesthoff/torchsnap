// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

use crate::{BundleInstaller, PlatformError, PlatformResult, SignaturePolicy};

use super::Unsupported;

impl BundleInstaller for Unsupported {
    fn locate(&self) -> PlatformResult<PathBuf> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::locate",
        })
    }
    fn staging_root(&self, _bundle: &Path) -> PlatformResult<PathBuf> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::staging_root",
        })
    }
    fn volume_is_read_only(&self, _bundle: &Path) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::volume_is_read_only",
        })
    }
    fn volume_is_disk_image(&self, _bundle: &Path) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::volume_is_disk_image",
        })
    }
    fn bundle_is_writable(&self, _bundle: &Path) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::bundle_is_writable",
        })
    }
    fn volume_can_swap(&self, _bundle: &Path) -> PlatformResult<bool> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::volume_can_swap",
        })
    }
    fn verify_staged(&self, _staged: &Path, _policy: SignaturePolicy) -> PlatformResult<()> {
        Err(PlatformError::Unsupported {
            operation: "BundleInstaller::verify_staged",
        })
    }
    fn install(&self, _staged: &Path, _bundle: &Path, _thread: &str) -> PlatformResult<()> {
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
