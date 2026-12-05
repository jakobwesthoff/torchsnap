// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Contents/Resources` of the bundle, an override, and the checkout
//! in debug builds only.

use std::path::PathBuf;

use crate::{ResourceName, Resources};

/// The environment variable that points at a directory laid out like
/// `Contents/Resources`, for a binary that runs outside a bundle.
pub const RESOURCE_DIR_ENV: &str = "TORCHSNAP_RESOURCE_DIR";

/// Where the checkout is, in debug builds: `TORCHSNAP_REPO_ROOT`, else the
/// checkout this crate was built from. A release build has none, so the
/// binary carries no path of the machine that built it.
#[cfg(debug_assertions)]
fn checkout_root() -> Option<PathBuf> {
    std::env::var_os("TORCHSNAP_REPO_ROOT")
        .map(PathBuf::from)
        .or_else(|| Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")))
}

#[cfg(not(debug_assertions))]
fn checkout_root() -> Option<PathBuf> {
    None
}

/// Finds the shipped files for the running binary.
pub struct MacResources {
    override_dir: Option<PathBuf>,
    exe: Option<PathBuf>,
    checkout: Option<PathBuf>,
}

impl MacResources {
    /// The places of this process: the environment, the running binary and
    /// the debug checkout.
    pub fn new() -> Self {
        Self::with_places(
            std::env::var_os(RESOURCE_DIR_ENV).map(PathBuf::from),
            std::env::current_exe().ok(),
            checkout_root(),
        )
    }

    /// Explicit places, for tests with a fake bundle layout.
    pub fn with_places(
        override_dir: Option<PathBuf>,
        exe: Option<PathBuf>,
        checkout: Option<PathBuf>,
    ) -> Self {
        Self {
            override_dir,
            exe,
            checkout,
        }
    }

    /// `Contents/Resources` when the binary is `Contents/MacOS/<name>`.
    fn bundle_dir(&self) -> Option<PathBuf> {
        let macos_dir = self.exe.as_deref()?.parent()?;
        if macos_dir.file_name()? != "MacOS" {
            return None;
        }
        let dir = macos_dir.parent()?.join("Resources");
        dir.is_dir().then_some(dir)
    }

    /// The directories laid out like `Contents/Resources`, in order of
    /// preference.
    fn layout_dirs(&self) -> impl Iterator<Item = PathBuf> {
        let override_dir = self.override_dir.clone().filter(|dir| dir.is_dir());
        override_dir.into_iter().chain(self.bundle_dir())
    }
}

impl Default for MacResources {
    fn default() -> Self {
        Self::new()
    }
}

impl Resources for MacResources {
    fn resource_dir(&self) -> Option<PathBuf> {
        self.layout_dirs().next()
    }

    fn resolve(&self, name: ResourceName) -> Option<PathBuf> {
        let in_layout = self.layout_dirs().map(|dir| dir.join(name.bundle_path()));
        let in_checkout = self
            .checkout
            .iter()
            .map(|root| root.join(name.checkout_path()));
        in_layout.chain(in_checkout).find(|path| path.exists())
    }
}

#[cfg(test)]
#[path = "resources_tests.rs"]
mod tests;
