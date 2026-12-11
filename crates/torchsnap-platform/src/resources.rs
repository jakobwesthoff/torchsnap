// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The resource directory of the install, an override, and the checkout
//! in debug builds only. Each system's `platform()` picks the
//! [`InstallLayout`] its installs have.

use std::path::{Path, PathBuf};

use crate::{ResourceName, Resources};

/// The environment variable that points at a directory laid out like the
/// resource directory, for a binary that runs outside an install.
const RESOURCE_DIR_ENV: &str = "TORCHSNAP_RESOURCE_DIR";

/// Where the checkout is, in debug builds: `TORCHSNAP_REPO_ROOT`, else the
/// checkout this crate was built from. A release build has none, so the
/// binary carries no path of the machine that built it.
#[cfg(debug_assertions)]
fn checkout_root() -> Option<PathBuf> {
    std::env::var_os("TORCHSNAP_REPO_ROOT")
        .map(PathBuf::from)
        .or_else(|| Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")))
}

#[cfg(not(debug_assertions))]
fn checkout_root() -> Option<PathBuf> {
    None
}

/// Where an installed binary's resource directory lies: the name of the
/// directory the binary sits in, and the resource directory below that
/// directory's parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallLayout {
    exe_dir: &'static str,
    resource_dir: &'static str,
}

impl InstallLayout {
    /// `Torchsnap.app/Contents/MacOS/torchsnap` with
    /// `Torchsnap.app/Contents/Resources`.
    pub const APP_BUNDLE: Self = Self {
        exe_dir: "MacOS",
        resource_dir: "Resources",
    };

    /// The resource directory of the binary `exe` when it sits in the
    /// layout's executable directory and the resource directory exists.
    fn resource_dir(self, exe: &Path) -> Option<PathBuf> {
        let exe_dir = exe.parent()?;
        if exe_dir.file_name()? != self.exe_dir {
            return None;
        }
        let dir = exe_dir.parent()?.join(self.resource_dir);
        dir.is_dir().then_some(dir)
    }
}

/// Finds the shipped files for the running binary.
pub struct ResourceLookup {
    layout: InstallLayout,
    override_dir: Option<PathBuf>,
    exe: Option<PathBuf>,
    checkout: Option<PathBuf>,
}

impl ResourceLookup {
    /// The places of this process: the environment, the running binary in
    /// `layout` and the debug checkout.
    pub fn for_process(layout: InstallLayout) -> Self {
        Self::with_places(
            layout,
            std::env::var_os(RESOURCE_DIR_ENV).map(PathBuf::from),
            std::env::current_exe().ok(),
            checkout_root(),
        )
    }

    /// Explicit places, for tests with a fake install.
    pub fn with_places(
        layout: InstallLayout,
        override_dir: Option<PathBuf>,
        exe: Option<PathBuf>,
        checkout: Option<PathBuf>,
    ) -> Self {
        Self {
            layout,
            override_dir,
            exe,
            checkout,
        }
    }

    /// The directories laid out like the resource directory, in order of
    /// preference.
    fn layout_dirs(&self) -> impl Iterator<Item = PathBuf> {
        let override_dir = self.override_dir.clone().filter(|dir| dir.is_dir());
        let install_dir = self
            .exe
            .as_deref()
            .and_then(|exe| self.layout.resource_dir(exe));
        override_dir.into_iter().chain(install_dir)
    }
}

impl Resources for ResourceLookup {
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
