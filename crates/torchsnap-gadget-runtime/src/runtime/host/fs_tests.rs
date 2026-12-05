// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bindings::torchsnap::host::filesystem::{FsError as Wit, Host};

use super::super::test_support::{OP, edit_caps, failures, state_with_console};
use super::*;
use torchsnap_base::paths::ParseTimeResolver;
use torchsnap_caps::FilesystemCap;
use torchsnap_console::Collector;

fn state_with_an_empty_allowlist(collector: &Collector) -> GadgetState {
    let mut state = state_with_console(collector);
    edit_caps(&mut state, |caps| {
        caps.filesystem = Some(std::sync::Arc::new(
            FilesystemCap::new(&[], &ParseTimeResolver).expect("no patterns compile"),
        ));
    });
    state
}

#[test]
fn a_gadget_without_the_capability_is_denied_as_before_and_it_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    let error = state.read("/x".into()).expect_err("no capability");

    assert!(
        matches!(&error, Wit::PermissionDenied(path) if path == "/x"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].message,
        "read_file failed: the gadget has no filesystem permission"
    );
    assert_eq!(records[0].gadget.as_deref(), Some("test-gadget"));
    assert_eq!(records[0].op, Some(OP));
}

#[test]
fn a_metadata_call_without_the_capability_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_console(&collector);

    state.metadata("/x".into()).expect_err("no capability");

    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(
        records[0].message,
        "metadata failed: the gadget has no filesystem permission"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_path_that_is_not_absolute_is_refused_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state.read("relative.txt".into()).expect_err("not absolute");

    assert!(
        matches!(&error, Wit::InvalidPath(why) if why == "must be absolute"),
        "{error:?}"
    );
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(
        records[0].message,
        "read_file failed: invalid path: must be absolute"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_file_is_not_found_as_before_and_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state
        .read("/no-such-dir-for-torchsnap-tests/file".into())
        .expect_err("nothing there");

    assert!(matches!(error, Wit::NotFound), "{error:?}");
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records[0].message, "read_file failed: not found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_metadata_call_for_a_missing_file_is_recorded() {
    let collector = Collector::new(true);
    let mut state = state_with_an_empty_allowlist(&collector);

    let error = state
        .metadata("/no-such-dir-for-torchsnap-tests/file".into())
        .expect_err("nothing there");

    assert!(matches!(error, Wit::NotFound), "{error:?}");
    let records = failures(&collector, "gadget.cap.filesystem");
    assert_eq!(records[0].message, "metadata failed: not found");
}

use super::super::super::limits::GuestExport;

#[test]
fn only_a_view_call_refuses_dataless_files() {
    assert!(!refuses_dataless(None));
    for export in [
        GuestExport::UiDescribe,
        GuestExport::UiOpen,
        GuestExport::UiUpdate,
        GuestExport::UiClose,
    ] {
        assert!(refuses_dataless(Some(export)), "{export:?}");
    }
    for export in [
        GuestExport::Enable,
        GuestExport::Disable,
        GuestExport::Search,
        GuestExport::QueryDescribe,
        GuestExport::GadgetEventsUpdate,
        GuestExport::GadgetEventsStats,
    ] {
        assert!(!refuses_dataless(Some(export)), "{export:?}");
    }
}

#[test]
fn a_dataless_file_is_not_downloaded() {
    // The gadget's `update` that `to_gadget` reaches runs in the same
    // view call, so only a task of the gadget may wait for the file:
    // the case says it, and the SDK's text gives the advice.
    assert!(matches!(
        Wit::from(FilesystemCapError::Dataless),
        Wit::NotDownloaded
    ));
}

#[test]
fn an_oversized_read_is_too_large() {
    assert!(matches!(
        Wit::from(FilesystemCapError::TooLarge(4_096)),
        Wit::TooLarge(4_096)
    ));
}

#[test]
fn a_directory_is_not_a_file() {
    assert!(matches!(
        Wit::from(FilesystemCapError::NotAFile),
        Wit::NotAFile
    ));
}

#[test]
fn an_io_failure_stays_io_with_its_text() {
    let error = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe");
    assert!(matches!(
        Wit::from(FilesystemCapError::Io(error)),
        Wit::Io(text) if text == "pipe"
    ));
}

#[test]
fn a_metadata_size_is_in_bytes() {
    let metadata = bindings::torchsnap::host::filesystem::FileMetadata::from(FileMetadata {
        size: 12,
        modified_unix_ms: 3,
        is_symlink: false,
    });
    assert_eq!(metadata.size_bytes, 12);
    assert_eq!(metadata.modified_unix_ms, 3);
    assert!(metadata.props.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_file_reads_in_gadget_events_update_and_in_a_view_call() {
    let collector = Collector::new(true);
    let tmp = tempfile::tempdir().expect("tempdir");
    let file = tmp
        .path()
        .canonicalize()
        .expect("canonical")
        .join("notes.txt");
    std::fs::write(&file, b"milk").expect("write");
    let mut state = state_with_console(&collector);
    let pattern = file.to_str().expect("utf-8 path").to_owned();
    edit_caps(&mut state, |caps| {
        caps.filesystem = Some(std::sync::Arc::new(
            FilesystemCap::new(&[pattern], &ParseTimeResolver).expect("compiles"),
        ));
    });

    for export in [GuestExport::GadgetEventsUpdate, GuestExport::UiUpdate] {
        state.current_export = Some(export);
        let read = state.read(file.to_str().expect("utf-8 path").into());
        assert_eq!(read.expect("reads"), b"milk", "{export:?}");
    }
}

#[test]
fn a_filesystem_error_reaches_the_guest_in_its_own_case() {
    use torchsnap_caps::FilesystemCapError;

    assert!(matches!(
        Wit::from(FilesystemCapError::PermissionDenied("denied".into())),
        Wit::PermissionDenied(message) if message == "denied"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::InvalidPath("bad".into())),
        Wit::InvalidPath(message) if message == "bad"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::NotFound),
        Wit::NotFound
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::Io(std::io::Error::from_raw_os_error(13))),
        Wit::Io(message) if message == "Permission denied (os error 13)"
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::NotAFile),
        Wit::NotAFile
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::TooLarge(7)),
        Wit::TooLarge(7)
    ));
    assert!(matches!(
        Wit::from(FilesystemCapError::Dataless),
        Wit::NotDownloaded
    ));
}
