// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn a_bundle_below_a_read_only_mount_is_on_a_read_only_volume() {
    let fake = Fake::new();
    fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
    let bundle = fake.platform().bundle;

    let image = bundle.volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
    let drive = bundle.volume_is_read_only(Path::new("/Volumes/SSD/Applications/Torchsnap.app"));

    assert!(image.expect("the fake answers"));
    assert!(!drive.expect("the fake answers"));
}

#[test]
fn a_bundle_below_a_disk_image_mount_is_on_a_disk_image() {
    let fake = Fake::new();
    fake.state().disk_image_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
    let bundle = fake.platform().bundle;

    let image = bundle.volume_is_disk_image(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
    let share = bundle.volume_is_disk_image(Path::new("/Volumes/media/Torchsnap.app"));

    assert!(image.expect("the fake answers"));
    assert!(!share.expect("the fake answers"));
}

#[test]
fn a_bundle_below_an_unwritable_folder_is_not_writable() {
    let fake = Fake::new();
    fake.state().unwritable_folders = vec![PathBuf::from("/Applications")];
    let bundle = fake.platform().bundle;

    let shared = bundle.bundle_is_writable(Path::new("/Applications/Torchsnap.app"));
    let own = bundle.bundle_is_writable(Path::new("/Users/me/Applications/Torchsnap.app"));

    assert!(!shared.expect("the fake answers"));
    assert!(own.expect("the fake answers"));
}

#[test]
fn a_bundle_below_an_unswappable_mount_is_on_a_volume_that_cannot_swap() {
    let fake = Fake::new();
    fake.state().unswappable_volumes = vec![PathBuf::from("/Volumes/Stick")];
    let bundle = fake.platform().bundle;

    let stick = bundle.volume_can_swap(Path::new("/Volumes/Stick/Torchsnap.app"));
    let disk = bundle.volume_can_swap(Path::new("/Applications/Torchsnap.app"));

    assert!(!stick.expect("the fake answers"));
    assert!(disk.expect("the fake answers"));
}

#[test]
fn a_mount_point_is_matched_by_whole_path_components() {
    let fake = Fake::new();
    fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torch")];
    let read_only = fake
        .platform()
        .bundle
        .volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"))
        .expect("the fake answers");
    assert!(!read_only, "/Volumes/Torchsnap is another volume");
}

#[test]
fn staging_root_fails_for_a_bundle_without_a_parent() {
    let fake = Fake::new();
    let result = fake.platform().bundle.staging_root(Path::new("/"));
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: "BundleInstaller::staging_root",
            ..
        })
    ));
}
