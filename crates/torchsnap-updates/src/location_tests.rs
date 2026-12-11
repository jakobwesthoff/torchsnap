// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::cell::Cell;

use super::*;

/// The answer of a volume that is mounted writable.
fn writable() -> bool {
    false
}

/// A probe that must stay unused: the path alone settles the case.
fn never_asked() -> bool {
    panic!("the volume was asked although the path settles the case");
}

/// The answer of a bundle the user may change, or of a volume that can
/// swap.
fn yes() -> bool {
    true
}

#[test]
fn applications_folder_is_fine() {
    let bundle = Path::new("/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, yes, yes),
        None
    );
}

#[test]
fn user_applications_folder_is_fine() {
    let bundle = Path::new("/Users/someone/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, yes, yes),
        None
    );
}

#[test]
fn a_read_only_disk_image_under_volumes_is_a_disk_image() {
    let bundle = Path::new("/Volumes/Torchsnap/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, || true, || true, never_asked, never_asked),
        Some(LocationProblem::DiskImage)
    );
}

#[test]
fn a_read_only_volume_that_is_no_disk_image_has_its_own_problem() {
    let bundle = Path::new("/Volumes/media/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, || true, || false, never_asked, never_asked),
        Some(LocationProblem::ReadOnlyVolume)
    );
}

#[test]
fn the_disk_image_is_asked_only_about_a_read_only_volume_under_volumes() {
    for (path, read_only) in [
        ("/Applications/Torchsnap.app", true),
        ("/Volumes/SSD/Torchsnap.app", false),
    ] {
        let asked = Cell::new(0);
        let probe = || {
            asked.set(asked.get() + 1);
            true
        };
        install_location_problem(Path::new(path), || read_only, probe, yes, yes);
        assert_eq!(asked.get(), 0, "{path}");
    }
    let asked = Cell::new(0);
    let probe = || {
        asked.set(asked.get() + 1);
        true
    };
    install_location_problem(
        Path::new("/Volumes/Torchsnap/Torchsnap.app"),
        || true,
        probe,
        never_asked,
        never_asked,
    );
    assert_eq!(asked.get(), 1);
}

#[test]
fn the_read_only_volume_text_names_no_disk_image() {
    let message = LocationProblem::ReadOnlyVolume.message();
    assert_eq!(
        message,
        "Torchsnap runs from a read-only volume. Move it to Applications to update."
    );
    assert!(!message.contains("disk image"));
}

#[test]
fn the_not_in_bundle_text_sends_the_user_to_the_download() {
    let message = LocationProblem::NotInBundle.message();
    assert_eq!(
        message,
        "Torchsnap is not running from an app bundle and cannot update itself. \
             Download the new version instead."
    );
    assert!(!message.contains("disk image"));
}

#[test]
fn the_no_installer_text_sends_the_user_to_the_release_page() {
    assert_eq!(
        LocationProblem::NoInstaller.message(),
        "The Linux version of Torchsnap can't update itself yet. Download the new version \
         from its release page and install it the way you installed this one."
    );
}

#[test]
fn an_app_on_a_writable_external_volume_is_fine() {
    let bundle = Path::new("/Volumes/SSD/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, writable, never_asked, yes, yes),
        None
    );
}

#[test]
fn the_volume_is_asked_exactly_once_for_a_path_under_volumes() {
    let asked = Cell::new(0);
    let probe = || {
        asked.set(asked.get() + 1);
        false
    };
    install_location_problem(
        Path::new("/Volumes/SSD/Torchsnap.app"),
        probe,
        never_asked,
        yes,
        yes,
    );
    assert_eq!(asked.get(), 1);
}

#[test]
fn translocated_copy_is_detected() {
    let bundle =
        Path::new("/private/var/folders/xy/abc/T/AppTranslocation/1234-ABCD/d/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, never_asked, never_asked),
        Some(LocationProblem::Translocated)
    );
}

#[test]
fn a_folder_merely_named_like_volumes_is_fine() {
    let bundle = Path::new("/Users/someone/Volumes/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, yes, yes),
        None
    );
}

#[test]
fn a_path_that_is_no_app_bundle_cannot_update_itself() {
    for path in [
        "/Users/someone/torchsnap/target/debug",
        "/Applications/Torchsnap",
        "/Applications/Torchsnap.app/Contents/MacOS",
        "/Volumes/SSD/Torchsnap",
    ] {
        assert_eq!(
            install_location_problem(
                Path::new(path),
                never_asked,
                never_asked,
                never_asked,
                never_asked
            ),
            Some(LocationProblem::NotInBundle),
            "{path}"
        );
    }
}

#[test]
fn a_bundle_the_user_may_not_change_cannot_update_itself() {
    let bundle = Path::new("/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, || false, never_asked),
        Some(LocationProblem::NotWritable)
    );
}

#[test]
fn a_volume_without_the_swap_cannot_update_its_app() {
    let bundle = Path::new("/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, yes, || false),
        Some(LocationProblem::NoAtomicSwap)
    );
}

#[test]
fn an_unwritable_bundle_on_a_volume_without_the_swap_is_unwritable_first() {
    let bundle = Path::new("/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, never_asked, never_asked, || false, || false),
        Some(LocationProblem::NotWritable)
    );
}

#[test]
fn a_read_only_volume_is_judged_before_its_folders_rights() {
    let bundle = Path::new("/Volumes/Torchsnap/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, || true, || true, never_asked, never_asked),
        Some(LocationProblem::DiskImage)
    );
}

#[test]
fn a_writable_external_volume_without_the_swap_cannot_update_its_app() {
    let bundle = Path::new("/Volumes/SSD/Applications/Torchsnap.app");
    assert_eq!(
        install_location_problem(bundle, writable, never_asked, yes, || false),
        Some(LocationProblem::NoAtomicSwap)
    );
}

#[test]
fn the_rights_and_the_swap_are_asked_once_each_for_an_app_that_can_update() {
    let rights = Cell::new(0);
    let swaps = Cell::new(0);
    let problem = install_location_problem(
        Path::new("/Applications/Torchsnap.app"),
        never_asked,
        never_asked,
        || {
            rights.set(rights.get() + 1);
            true
        },
        || {
            swaps.set(swaps.get() + 1);
            true
        },
    );
    assert_eq!(problem, None);
    assert_eq!((rights.get(), swaps.get()), (1, 1));
}

#[test]
fn the_swap_is_not_asked_once_the_rights_refuse() {
    let swaps = Cell::new(0);
    install_location_problem(
        Path::new("/Applications/Torchsnap.app"),
        never_asked,
        never_asked,
        || false,
        || {
            swaps.set(swaps.get() + 1);
            true
        },
    );
    assert_eq!(swaps.get(), 0);
}

#[test]
fn the_not_writable_text_names_the_folder_and_sends_the_user_to_the_download() {
    assert_eq!(
        LocationProblem::NotWritable.message(),
        "Torchsnap cannot update itself because your account may not change the folder \
         it is in. Download the new version instead."
    );
}

#[test]
fn the_no_atomic_swap_text_names_the_volume_and_sends_the_user_to_the_download() {
    assert_eq!(
        LocationProblem::NoAtomicSwap.message(),
        "Torchsnap cannot update itself on this volume, which cannot replace an app in \
         one step. Download the new version instead."
    );
}
