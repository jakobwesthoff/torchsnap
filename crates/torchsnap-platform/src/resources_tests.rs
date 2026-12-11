// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use std::fs;

/// `<root>/Torchsnap.app/Contents/{MacOS/torchsnap,Resources/<names>}`.
fn bundle(root: &Path, names: &[ResourceName]) -> PathBuf {
    let contents = root.join("Torchsnap.app/Contents");
    fs::create_dir_all(contents.join("MacOS")).expect("create MacOS");
    fs::create_dir_all(contents.join("Resources")).expect("create Resources");
    for name in names {
        let path = contents.join("Resources").join(name.bundle_path());
        match name {
            // The pack and the acknowledgements are files, the other
            // names are directories.
            ResourceName::Mascots => fs::write(&path, b"pack").expect("create pack"),
            ResourceName::Acknowledgements => {
                fs::write(&path, b"text").expect("create acknowledgements");
            }
            _ => fs::create_dir_all(&path).expect("create resource"),
        }
    }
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
    let exe = bundle(tmp.path(), &[ResourceName::Mascots]);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    let dir = tmp.path().join("Torchsnap.app/Contents/Resources");
    assert_eq!(resources.resource_dir(), Some(dir.clone()));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(dir.join("mascots.pack"))
    );
}

#[test]
fn a_binary_outside_a_bundle_has_no_resource_dir() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(tmp.path().join("target/debug")).expect("create dir");
    let exe = tmp.path().join("target/debug/torchsnap");
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    assert_eq!(resources.resource_dir(), None);
}

#[test]
fn the_override_wins_over_the_bundle_and_falls_through_for_missing_names() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Mascots, ResourceName::Gadgets]);
    let over = tmp.path().join("override");
    fs::create_dir_all(&over).expect("create override dir");
    fs::write(over.join("mascots.pack"), b"pack").expect("create override");
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        Some(over.clone()),
        Some(exe),
        None,
    );
    assert_eq!(resources.resource_dir(), Some(over.clone()));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(over.join("mascots.pack"))
    );
    let bundled = tmp.path().join("Torchsnap.app/Contents/Resources/gadgets");
    assert_eq!(resources.resolve(ResourceName::Gadgets), Some(bundled));
}

#[test]
fn a_missing_override_directory_is_ignored() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        Some(tmp.path().join("nowhere")),
        Some(exe),
        None,
    );
    assert_eq!(
        resources.resource_dir(),
        Some(tmp.path().join("Torchsnap.app/Contents/Resources"))
    );
}

#[test]
fn the_checkout_is_the_last_choice() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Mascots]);
    let repo = checkout(tmp.path(), &[ResourceName::Mascots]);
    let resources =
        ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), Some(repo));
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(
            tmp.path()
                .join("Torchsnap.app/Contents/Resources/mascots.pack")
        )
    );
    assert_eq!(resources.resolve(ResourceName::Gadgets), None);
}

#[test]
fn a_bundle_without_the_pack_falls_back_to_the_checkout_directory() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let repo = checkout(tmp.path(), &[ResourceName::Mascots]);
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        None,
        Some(exe),
        Some(repo.clone()),
    );
    assert_eq!(
        resources.resolve(ResourceName::Mascots),
        Some(repo.join("assets/mascot"))
    );
}

#[test]
fn the_acknowledgements_file_is_found_in_the_bundle() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[ResourceName::Acknowledgements]);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
    assert_eq!(
        resources.resolve(ResourceName::Acknowledgements),
        Some(
            tmp.path()
                .join("Torchsnap.app/Contents/Resources/ACKNOWLEDGEMENTS.txt")
        )
    );
}

#[test]
fn outside_a_bundle_the_acknowledgements_are_the_notices_of_the_checkout() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).expect("create repo");
    fs::write(repo.join("THIRD-PARTY-NOTICES"), b"notices").expect("create notices");
    let resources = ResourceLookup::with_places(
        InstallLayout::APP_BUNDLE,
        None,
        Some(exe),
        Some(repo.clone()),
    );
    assert_eq!(
        resources.resolve(ResourceName::Acknowledgements),
        Some(repo.join("THIRD-PARTY-NOTICES"))
    );
}

#[test]
fn without_a_checkout_nothing_outside_the_bundle_resolves() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let exe = bundle(tmp.path(), &[]);
    checkout(tmp.path(), &ResourceName::ALL);
    let resources = ResourceLookup::with_places(InstallLayout::APP_BUNDLE, None, Some(exe), None);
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
