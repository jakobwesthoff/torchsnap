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

    /// `<prefix>/bin/torchsnap` with `<prefix>/share/torchsnap`: the
    /// AppImage, the tarball and distribution packages on Linux (ADR 149).
    pub const UNIX_PREFIX: Self = Self {
        exe_dir: "bin",
        resource_dir: "share/torchsnap",
    };

    /// The resource directory the binary `exe` has in this layout, whether
    /// it exists or not. `None` when `exe` does not sit in the layout's
    /// executable directory, as a binary in a build directory does.
    fn resource_dir(self, exe: &Path) -> Option<PathBuf> {
        let exe_dir = exe.parent()?;
        if exe_dir.file_name()? != self.exe_dir {
            return None;
        }
        Some(exe_dir.parent()?.join(self.resource_dir))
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
        let lookup = Self::with_places(
            layout,
            std::env::var_os(RESOURCE_DIR_ENV).map(PathBuf::from),
            std::env::current_exe().ok(),
            checkout_root(),
        );
        // A broken install starts without its bundled gadgets, mascots and
        // acknowledgements and has no other place to take them from, so the
        // log names the directory it lacks.
        if let Some(dir) = lookup.missing_install_dir() {
            log::warn!(path:% = dir.display(); "Found no resource directory of the install at {}", dir.display());
        }
        lookup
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

    /// The resource directory of the install the binary sits in, when it
    /// sits in one, whether the directory exists or not.
    fn install_dir(&self) -> Option<PathBuf> {
        self.layout.resource_dir(self.exe.as_deref()?)
    }

    /// The resource directory of a broken install: the binary sits in the
    /// layout's executable directory, but the resource directory beside it
    /// does not exist.
    fn missing_install_dir(&self) -> Option<PathBuf> {
        self.install_dir().filter(|dir| !dir.is_dir())
    }

    /// The directories laid out like the resource directory, in order of
    /// preference.
    fn layout_dirs(&self) -> impl Iterator<Item = PathBuf> {
        let override_dir = self.override_dir.clone().filter(|dir| dir.is_dir());
        let install_dir = self.install_dir().filter(|dir| dir.is_dir());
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
