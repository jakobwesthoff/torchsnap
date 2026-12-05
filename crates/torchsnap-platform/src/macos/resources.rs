// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `Contents/Resources` of the bundle, an override, and the checkout
//! in debug builds only.

// Only the debug `checkout_root` builds a path from a `&Path`.
#[cfg(debug_assertions)]
use std::path::Path;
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
        .or_else(|| Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")))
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
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    /// `<root>/Torchsnap.app/Contents/{MacOS/torchsnap,Resources/<names>}`.
    fn bundle(root: &Path, names: &[ResourceName]) -> PathBuf {
        let contents = root.join("Torchsnap.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).expect("create MacOS");
        for name in names {
            fs::create_dir_all(contents.join("Resources").join(name.bundle_path()))
                .expect("create resource");
        }
        fs::create_dir_all(contents.join("Resources")).expect("create Resources");
        contents.join("MacOS/torchsnap")
    }

    fn checkout(root: &Path, names: &[ResourceName]) -> PathBuf {
        let repo = root.join("repo");
        for name in names {
            fs::create_dir_all(repo.join(name.checkout_path())).expect("create checkout dir");
        }
        repo
    }

    #[test]
    fn the_bundle_of_the_running_binary_is_found() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = bundle(tmp.path(), &[ResourceName::MascotImages]);
        let resources = MacResources::with_places(None, Some(exe), None);
        let dir = tmp.path().join("Torchsnap.app/Contents/Resources");
        assert_eq!(resources.resource_dir(), Some(dir.clone()));
        assert_eq!(
            resources.resolve(ResourceName::MascotImages),
            Some(dir.join("mascot/images"))
        );
    }

    #[test]
    fn a_binary_outside_a_bundle_has_no_resource_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(tmp.path().join("target/debug")).expect("create dir");
        let exe = tmp.path().join("target/debug/torchsnap");
        let resources = MacResources::with_places(None, Some(exe), None);
        assert_eq!(resources.resource_dir(), None);
    }

    #[test]
    fn the_override_wins_over_the_bundle_and_falls_through_for_missing_names() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = bundle(
            tmp.path(),
            &[ResourceName::MascotImages, ResourceName::Gadgets],
        );
        let over = tmp.path().join("override");
        fs::create_dir_all(over.join("mascot/images")).expect("create override");
        let resources = MacResources::with_places(Some(over.clone()), Some(exe), None);
        assert_eq!(resources.resource_dir(), Some(over.clone()));
        assert_eq!(
            resources.resolve(ResourceName::MascotImages),
            Some(over.join("mascot/images"))
        );
        let bundled = tmp.path().join("Torchsnap.app/Contents/Resources/gadgets");
        assert_eq!(resources.resolve(ResourceName::Gadgets), Some(bundled));
    }

    #[test]
    fn a_missing_override_directory_is_ignored() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = bundle(tmp.path(), &[]);
        let resources =
            MacResources::with_places(Some(tmp.path().join("nowhere")), Some(exe), None);
        assert_eq!(
            resources.resource_dir(),
            Some(tmp.path().join("Torchsnap.app/Contents/Resources"))
        );
    }

    #[test]
    fn the_checkout_is_the_last_choice() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = bundle(tmp.path(), &[ResourceName::MascotImages]);
        let repo = checkout(
            tmp.path(),
            &[ResourceName::MascotImages, ResourceName::MascotDerived],
        );
        let resources = MacResources::with_places(None, Some(exe), Some(repo.clone()));
        assert_eq!(
            resources.resolve(ResourceName::MascotImages),
            Some(
                tmp.path()
                    .join("Torchsnap.app/Contents/Resources/mascot/images")
            )
        );
        assert_eq!(
            resources.resolve(ResourceName::MascotDerived),
            Some(repo.join("assets/mascot"))
        );
        assert_eq!(resources.resolve(ResourceName::Gadgets), None);
    }

    #[test]
    fn without_a_checkout_nothing_outside_the_bundle_resolves() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let exe = bundle(tmp.path(), &[]);
        checkout(tmp.path(), &ResourceName::ALL);
        let resources = MacResources::with_places(None, Some(exe), None);
        for name in ResourceName::ALL {
            assert_eq!(resources.resolve(name), None, "{name:?}");
        }
    }

    #[cfg(not(debug_assertions))]
    #[test]
    fn a_release_build_has_no_checkout_place() {
        assert_eq!(super::checkout_root(), None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_debug_build_finds_its_checkout() {
        let root = super::checkout_root().expect("debug builds know the checkout");
        assert!(root.join("packaging/macos/resources.manifest").is_file());
    }
}
