// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use super::*;

const OPERATION: &str = "BundleInstaller::install";

/// Sets the mode of `path` and puts the old one back on drop, so a failing
/// assertion leaves nothing the temp dir cannot delete.
struct Mode<'a> {
    path: &'a Path,
    saved: u32,
}

impl<'a> Mode<'a> {
    fn set(path: &'a Path, mode: u32) -> Self {
        let saved = fs::metadata(path)
            .expect("the path exists")
            .permissions()
            .mode();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode is settable");
        Self { path, saved }
    }
}

impl Drop for Mode<'_> {
    fn drop(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "a failed restore in a test guard leaves a temp dir the OS cleans up"
        )]
        let _ = fs::set_permissions(self.path, fs::Permissions::from_mode(self.saved));
    }
}

/// Whether the tests run as root, for whom `access` says yes to every
/// mode, so a refused folder cannot be built.
fn running_as_root() -> bool {
    // SAFETY: `geteuid` takes no arguments and cannot fail.
    unsafe { libc::geteuid() == 0 }
}

fn bundle_in(dir: &Path) -> std::path::PathBuf {
    let bundle = dir.join("Torchsnap.app");
    fs::create_dir(&bundle).expect("the bundle folder is creatable");
    bundle
}

#[test]
fn a_bundle_in_a_writable_folder_may_be_swapped_in_place() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let bundle = bundle_in(dir.path());
    assert!(may_swap_in_place(&bundle).expect("both paths exist"));
}

#[test]
fn a_folder_the_user_may_not_change_blocks_the_swap() {
    if running_as_root() {
        return;
    }
    let dir = tempfile::tempdir().expect("a temp dir");
    let bundle = bundle_in(dir.path());
    let _mode = Mode::set(dir.path(), 0o555);
    assert!(!may_swap_in_place(&bundle).expect("both paths exist"));
}

#[test]
fn a_bundle_the_user_may_not_change_blocks_the_swap() {
    if running_as_root() {
        return;
    }
    let dir = tempfile::tempdir().expect("a temp dir");
    let bundle = bundle_in(dir.path());
    let _mode = Mode::set(&bundle, 0o555);
    assert!(!may_swap_in_place(&bundle).expect("both paths exist"));
}

#[test]
fn a_folder_the_user_may_write_but_not_enter_blocks_the_swap() {
    if running_as_root() {
        return;
    }
    let dir = tempfile::tempdir().expect("a temp dir");
    let bundle = bundle_in(dir.path());
    let _mode = Mode::set(dir.path(), 0o600);
    assert!(!may_swap_in_place(&bundle).expect("the parent exists"));
}

#[test]
fn a_missing_bundle_is_an_error_and_not_a_refusal() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let error = may_swap_in_place(&dir.path().join("Gone.app")).expect_err("no such bundle");
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_path_without_a_parent_is_an_error() {
    let error = may_swap_in_place(Path::new("/")).expect_err("the root has no parent");
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn a_path_with_a_nul_byte_is_an_error() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let bundle = dir.path().join("Torchsnap\0.app");
    assert!(may_swap_in_place(&bundle).is_err());
}

#[test]
fn a_file_system_without_the_swap_is_a_cannot_swap_error() {
    let error = swap_failure(OPERATION, io::Error::from_raw_os_error(libc::ENOTSUP));
    assert!(
        matches!(error, PlatformError::CannotSwap { operation, .. } if operation == OPERATION),
        "{error:?}"
    );
}

#[test]
fn a_refused_permission_is_a_not_writable_error() {
    for errno in [libc::EACCES, libc::EPERM, libc::EROFS] {
        let error = swap_failure(OPERATION, io::Error::from_raw_os_error(errno));
        assert!(
            matches!(error, PlatformError::NotWritable { operation, .. } if operation == OPERATION),
            "errno {errno}: {error:?}"
        );
    }
}

#[test]
fn another_swap_error_stays_a_plain_failure_with_its_cause() {
    let error = swap_failure(OPERATION, io::Error::from_raw_os_error(libc::ENOENT));
    let PlatformError::Failed { operation, source } = error else {
        panic!("expected a plain failure, got {error:?}");
    };
    assert_eq!(operation, OPERATION);
    let io = source
        .downcast_ref::<io::Error>()
        .expect("the cause is the io error");
    assert_eq!(io.raw_os_error(), Some(libc::ENOENT));
}

#[test]
fn an_error_without_an_error_number_stays_a_plain_failure() {
    let error = swap_failure(OPERATION, io::Error::other("no number"));
    assert!(matches!(error, PlatformError::Failed { .. }), "{error:?}");
}

#[test]
fn only_apfs_can_swap() {
    assert!(type_can_swap("apfs"));
    for name in ["hfs", "exfat", "msdos", "smbfs", "nfs", "APFS", ""] {
        assert!(!type_can_swap(name), "{name}");
    }
}
