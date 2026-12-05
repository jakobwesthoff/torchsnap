// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The fake installer moves no files and starts nothing. It records each
//! call and answers with the error a test chose in
//! [`FakeState::bundle_errors`](super::FakeState::bundle_errors), so the
//! update model's failure paths run without a bundle on disk. Its staging
//! root is the bundle's parent.

use std::path::{Path, PathBuf};

use crate::{BundleInstaller, PlatformError, PlatformResult, SignaturePolicy};

use super::Fake;

impl Fake {
    /// Records the call, then fails with the error chosen for `operation`,
    /// if any.
    fn bundle_call(
        &self,
        operation: &'static str,
        detail: impl std::fmt::Display,
    ) -> PlatformResult<()> {
        self.record(operation, detail)?;
        match self.state().bundle_errors.get(operation) {
            Some(make) => Err((make.0)()),
            None => Ok(()),
        }
    }
}

impl BundleInstaller for Fake {
    fn locate(&self) -> PlatformResult<PathBuf> {
        self.bundle_call("BundleInstaller::locate", "")?;
        self.state()
            .bundle_path
            .clone()
            .ok_or_else(|| PlatformError::failed("BundleInstaller::locate", "no bundle set"))
    }

    fn staging_root(&self, bundle: &Path) -> PlatformResult<PathBuf> {
        self.bundle_call("BundleInstaller::staging_root", bundle.display())?;
        bundle.parent().map(Path::to_path_buf).ok_or_else(|| {
            PlatformError::failed("BundleInstaller::staging_root", "the bundle has no parent")
        })
    }

    fn volume_is_read_only(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::volume_is_read_only", bundle.display())?;
        Ok(self
            .state()
            .read_only_volumes
            .iter()
            .any(|mount| bundle.starts_with(mount)))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::volume_is_disk_image", bundle.display())?;
        Ok(self
            .state()
            .disk_image_volumes
            .iter()
            .any(|mount| bundle.starts_with(mount)))
    }

    fn bundle_is_writable(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::bundle_is_writable", bundle.display())?;
        Ok(!self
            .state()
            .unwritable_folders
            .iter()
            .any(|folder| bundle.starts_with(folder)))
    }

    fn volume_can_swap(&self, bundle: &Path) -> PlatformResult<bool> {
        self.bundle_call("BundleInstaller::volume_can_swap", bundle.display())?;
        Ok(!self
            .state()
            .unswappable_volumes
            .iter()
            .any(|mount| bundle.starts_with(mount)))
    }

    fn verify_staged(&self, staged: &Path, policy: SignaturePolicy) -> PlatformResult<()> {
        self.bundle_call(
            "BundleInstaller::verify_staged",
            format!("{} {policy:?}", staged.display()),
        )
    }

    fn install(&self, staged: &Path, bundle: &Path, thread: &str) -> PlatformResult<()> {
        self.bundle_call(
            "BundleInstaller::install",
            format!("{} -> {} in {thread}", staged.display(), bundle.display()),
        )
    }

    fn relaunch(&self, bundle: &Path) -> PlatformResult<()> {
        self.bundle_call("BundleInstaller::relaunch", bundle.display())
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
