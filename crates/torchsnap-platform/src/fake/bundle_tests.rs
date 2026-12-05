// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn records_each_call_with_its_paths() {
    let fake = Fake::new();
    fake.state().bundle_path = Some(PathBuf::from("/Applications/Torchsnap.app"));
    let bundle = fake.platform().bundle;

    let located = bundle.locate().expect("the fake has a bundle");
    let root = bundle.staging_root(&located).expect("the fake has a root");
    let staged = root.join("stage/Torchsnap.app");
    bundle
        .verify_staged(&staged, SignaturePolicy::MatchRunningApp)
        .expect("the fake verifies");
    bundle
        .install(&staged, &located)
        .expect("the fake installs");
    bundle.relaunch(&located).expect("the fake relaunches");

    assert_eq!(root, Path::new("/Applications"));
    assert_eq!(
        fake.calls(),
        [
            "BundleInstaller::locate",
            "BundleInstaller::staging_root /Applications/Torchsnap.app",
            "BundleInstaller::verify_staged /Applications/stage/Torchsnap.app MatchRunningApp",
            "BundleInstaller::install /Applications/stage/Torchsnap.app -> /Applications/Torchsnap.app",
            "BundleInstaller::relaunch /Applications/Torchsnap.app",
        ]
    );
}

#[test]
fn a_bundle_below_a_read_only_mount_is_on_a_read_only_volume() {
    let fake = Fake::new();
    fake.state().read_only_volumes = vec![PathBuf::from("/Volumes/Torchsnap")];
    let bundle = fake.platform().bundle;

    let image = bundle.volume_is_read_only(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
    let drive = bundle.volume_is_read_only(Path::new("/Volumes/SSD/Applications/Torchsnap.app"));

    assert!(image.expect("the fake answers"));
    assert!(!drive.expect("the fake answers"));
    assert_eq!(
        fake.calls(),
        [
            "BundleInstaller::volume_is_read_only /Volumes/Torchsnap/Torchsnap.app",
            "BundleInstaller::volume_is_read_only /Volumes/SSD/Applications/Torchsnap.app",
        ]
    );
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
    assert_eq!(
        fake.calls(),
        [
            "BundleInstaller::volume_is_disk_image /Volumes/Torchsnap/Torchsnap.app",
            "BundleInstaller::volume_is_disk_image /Volumes/media/Torchsnap.app",
        ]
    );
}

#[test]
fn the_disk_image_probe_fails_when_a_test_chose_it() {
    let fake = Fake::new();
    fake.fail("BundleInstaller::volume_is_disk_image");
    let result = fake
        .platform()
        .bundle
        .volume_is_disk_image(Path::new("/Volumes/Torchsnap/Torchsnap.app"));
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: "BundleInstaller::volume_is_disk_image",
            ..
        })
    ));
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
    assert_eq!(
        fake.calls(),
        [
            "BundleInstaller::bundle_is_writable /Applications/Torchsnap.app",
            "BundleInstaller::bundle_is_writable /Users/me/Applications/Torchsnap.app",
        ]
    );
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
    assert_eq!(
        fake.calls(),
        [
            "BundleInstaller::volume_can_swap /Volumes/Stick/Torchsnap.app",
            "BundleInstaller::volume_can_swap /Applications/Torchsnap.app",
        ]
    );
}

#[test]
fn the_writability_and_swap_probes_fail_when_a_test_chose_them() {
    let fake = Fake::new();
    fake.fail("BundleInstaller::bundle_is_writable");
    fake.fail("BundleInstaller::volume_can_swap");
    let bundle = fake.platform().bundle;
    let path = Path::new("/Applications/Torchsnap.app");

    assert!(matches!(
        bundle.bundle_is_writable(path),
        Err(PlatformError::Failed {
            operation: "BundleInstaller::bundle_is_writable",
            ..
        })
    ));
    assert!(matches!(
        bundle.volume_can_swap(path),
        Err(PlatformError::Failed {
            operation: "BundleInstaller::volume_can_swap",
            ..
        })
    ));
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
fn the_volume_probe_fails_when_a_test_chose_it() {
    let fake = Fake::new();
    fake.fail("BundleInstaller::volume_is_read_only");
    let result = fake
        .platform()
        .bundle
        .volume_is_read_only(Path::new("/Applications/Torchsnap.app"));
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: "BundleInstaller::volume_is_read_only",
            ..
        })
    ));
}

#[test]
fn locate_fails_without_a_bundle() {
    let fake = Fake::new();
    let error = fake.platform().bundle.locate().expect_err("no bundle set");
    assert!(matches!(
        error,
        PlatformError::Failed {
            operation: "BundleInstaller::locate",
            ..
        }
    ));
}

fn refused_swap() -> PlatformError {
    PlatformError::NotWritable {
        operation: "BundleInstaller::install",
        source: "Operation not permitted".into(),
    }
}

#[test]
fn returns_the_error_a_test_chose_and_still_records_the_call() {
    let fake = Fake::new();
    fake.fail_bundle("BundleInstaller::install", refused_swap);
    fake.fail_bundle("BundleInstaller::verify_staged", || {
        PlatformError::CannotSwap {
            operation: "BundleInstaller::verify_staged",
            source: "Operation not supported".into(),
        }
    });
    let bundle = fake.platform().bundle;

    let installed = bundle.install(Path::new("/s/T.app"), Path::new("/a/T.app"));
    let verified = bundle.verify_staged(Path::new("/s/T.app"), SignaturePolicy::MatchRunningApp);
    let relaunched = bundle.relaunch(Path::new("/a/T.app"));

    assert!(matches!(installed, Err(PlatformError::NotWritable { .. })));
    assert!(matches!(verified, Err(PlatformError::CannotSwap { .. })));
    assert!(relaunched.is_ok());
    assert_eq!(fake.calls().len(), 3);
}

#[test]
fn a_failing_operation_builds_a_new_error_for_each_call() {
    let fake = Fake::new();
    fake.fail_bundle("BundleInstaller::install", refused_swap);
    let bundle = fake.platform().bundle;
    let call = || {
        bundle
            .install(Path::new("/s/T.app"), Path::new("/a/T.app"))
            .expect_err("the test chose to fail it")
    };

    let (first, second) = (call(), call());

    assert_eq!(first.to_string(), second.to_string());
    assert!(matches!(first, PlatformError::NotWritable { .. }));
    assert!(matches!(second, PlatformError::NotWritable { .. }));
}

#[test]
fn the_generic_failure_switch_applies_too() {
    let fake = Fake::new();
    fake.fail("BundleInstaller::relaunch");
    let result = fake.platform().bundle.relaunch(Path::new("/a/T.app"));
    assert!(matches!(
        result,
        Err(PlatformError::Failed {
            operation: "BundleInstaller::relaunch",
            ..
        })
    ));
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
