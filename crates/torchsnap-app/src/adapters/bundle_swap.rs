// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core's `BundleSwap` over the platform's `BundleInstaller`.
//!
//! The two traits have the same five operations. What differs is the
//! error: the platform reports what the operating system did, the engine
//! needs to know which step of the install failed. The mapping here keeps
//! `kept_backup` intact, because the engine decides from it whether its
//! staging directory may be deleted. A refused swap hands on the
//! platform error's own cause, so the window's detail names the cause and
//! not the operation; any other platform failure is handed on whole, so
//! its operation stays in the detail.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use torchsnap_core::error::Chain;
use torchsnap_core::updates::backend::{BundleSwap, SignaturePolicy as CorePolicy, SwapError};
use torchsnap_platform::{BundleInstaller, PlatformError, SignaturePolicy};

/// The running executable, which `SwapError::NotInBundle` names. An
/// empty path stands in when the OS cannot say, and the reason is logged.
fn running_executable() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|error| {
        log::warn!("the running executable is unknown: {error}");
        PathBuf::new()
    })
}

pub struct PlatformBundleSwap {
    installer: Arc<dyn BundleInstaller>,
    /// The running executable, named in [`SwapError::NotInBundle`].
    executable: Box<dyn Fn() -> PathBuf + Send + Sync>,
}

impl PlatformBundleSwap {
    pub fn new(installer: Arc<dyn BundleInstaller>) -> Self {
        Self::with_executable(installer, running_executable)
    }

    /// A swap that names `executable` instead of the running one, for
    /// tests.
    pub fn with_executable(
        installer: Arc<dyn BundleInstaller>,
        executable: impl Fn() -> PathBuf + Send + Sync + 'static,
    ) -> Self {
        Self {
            installer,
            executable: Box::new(executable),
        }
    }
}

/// The two crates define the policy once each, as neither may import the
/// other's.
fn platform_policy(policy: CorePolicy) -> SignaturePolicy {
    match policy {
        CorePolicy::MatchRunningApp => SignaturePolicy::MatchRunningApp,
        CorePolicy::AnyValid => SignaturePolicy::AnyValid,
    }
}

impl BundleSwap for PlatformBundleSwap {
    fn locate(&self) -> Result<PathBuf, SwapError> {
        // The platform's reason (a path that is no bundle, an unreadable
        // executable) is for the log; the window only needs to know the
        // copy is not an installed app.
        self.installer.locate().map_err(|error| {
            log::debug!("the running copy is not in a bundle: {}", Chain(&error));
            SwapError::NotInBundle((self.executable)())
        })
    }

    fn staging_root(&self, bundle: &Path) -> Result<PathBuf, SwapError> {
        self.installer
            .staging_root(bundle)
            .map_err(|error| SwapError::NoStagingRoot(Box::new(error)))
    }

    fn volume_is_read_only(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.installer
            .volume_is_read_only(bundle)
            .map_err(|error| SwapError::Volume(Box::new(error)))
    }

    fn volume_is_disk_image(&self, bundle: &Path) -> Result<bool, SwapError> {
        self.installer
            .volume_is_disk_image(bundle)
            .map_err(|error| SwapError::Volume(Box::new(error)))
    }

    fn verify_staged(&self, staged: &Path, policy: CorePolicy) -> Result<(), SwapError> {
        self.installer
            .verify_staged(staged, platform_policy(policy))
            .map_err(|error| SwapError::InvalidCodeSignature(Box::new(error)))
    }

    fn install(
        &self,
        staged: &Path,
        bundle: &Path,
        version: &str,
        policy: CorePolicy,
    ) -> Result<(), SwapError> {
        self.installer
            .install(staged, bundle, version, platform_policy(policy))
            .map_err(|error| match error {
                PlatformError::Cancelled { .. } => SwapError::AuthorizationCancelled,
                PlatformError::NotReplaced {
                    source,
                    kept_backup,
                    ..
                } => SwapError::Replace {
                    source,
                    kept_backup,
                },
                other => SwapError::Replace {
                    source: Box::new(other),
                    kept_backup: None,
                },
            })
    }

    fn relaunch(&self, bundle: &Path) -> Result<(), SwapError> {
        self.installer
            .relaunch(bundle)
            .map_err(|error| SwapError::Relaunch(Box::new(error)))
    }
}

#[cfg(test)]
#[path = "bundle_swap_tests.rs"]
mod tests;
