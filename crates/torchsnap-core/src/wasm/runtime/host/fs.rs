// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// FS host import — thin bridge
//
// Delegates to `FilesystemCap` for permission checking and
// I/O. This module provides only the `From` impls between
// native cap types and WIT types, plus the `Host` trait impl
// that routes through the capability.
// =========================================================

use crate::caps::{FileMetadata, FilesystemError};
use crate::wasm::bindings;

use super::super::GadgetState;

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<FilesystemError> for bindings::torchsnap::host::filesystem::FsError {
    fn from(e: FilesystemError) -> Self {
        use bindings::torchsnap::host::filesystem::FsError;
        match e {
            FilesystemError::PermissionDenied(msg) => FsError::PermissionDenied(msg),
            FilesystemError::InvalidPath(msg) => FsError::InvalidPath(msg),
            FilesystemError::NotFound => FsError::NotFound,
            FilesystemError::Io(source) => FsError::Io(source.to_string()),
            FilesystemError::NotRegularFile => FsError::NotAFile,
            FilesystemError::TooLarge(limit) => FsError::TooLarge(limit),
            FilesystemError::Dataless => FsError::NotDownloaded,
        }
    }
}

impl From<FileMetadata> for bindings::torchsnap::host::filesystem::FileMetadata {
    fn from(m: FileMetadata) -> Self {
        Self {
            size_bytes: m.size,
            modified_unix_ms: m.modified_unix_ms,
            is_symlink: m.is_symlink,
            props: Vec::new(),
        }
    }
}

// =========================================================
// Host trait impl
// =========================================================

/// What the record says when the gadget was provisioned without a
/// filesystem capability.
const NO_PERMISSION: &str = "the gadget has no filesystem permission";

/// A view's call refuses a file that is not downloaded: the launcher waits
/// for the call, and the download may take minutes. Every other call reads
/// it, waiting as long as it takes.
fn refuses_dataless(export: Option<super::super::limits::GuestExport>) -> bool {
    export.is_some_and(super::super::limits::GuestExport::is_ui)
}

impl bindings::torchsnap::host::filesystem::Host for GadgetState {
    fn read(
        &mut self,
        path: String,
    ) -> Result<Vec<u8>, bindings::torchsnap::host::filesystem::FsError> {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            self.log_cap_error("gadget.cap.filesystem", "read_file", &NO_PERMISSION);
            return Err(bindings::torchsnap::host::filesystem::FsError::PermissionDenied(path));
        };

        let read = filesystem.read_file(&path, refuses_dataless(self.current_export));
        self.logged("gadget.cap.filesystem", "read_file", read)
            .map_err(bindings::torchsnap::host::filesystem::FsError::from)
    }

    fn exists(&mut self, path: String) -> bool {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            return false;
        };

        filesystem.file_exists(&path)
    }

    fn metadata(
        &mut self,
        path: String,
    ) -> Result<
        bindings::torchsnap::host::filesystem::FileMetadata,
        bindings::torchsnap::host::filesystem::FsError,
    > {
        let Some(filesystem) = self.caps().filesystem.as_ref() else {
            self.log_cap_error("gadget.cap.filesystem", "metadata", &NO_PERMISSION);
            return Err(bindings::torchsnap::host::filesystem::FsError::PermissionDenied(path));
        };

        let metadata = filesystem.metadata(&path);
        self.logged("gadget.cap.filesystem", "metadata", metadata)
            .map(bindings::torchsnap::host::filesystem::FileMetadata::from)
            .map_err(bindings::torchsnap::host::filesystem::FsError::from)
    }
}

#[cfg(test)]
mod tests {
    use bindings::torchsnap::host::filesystem::{FsError as Wit, Host};

    use super::super::test_support::{OP, edit_caps, failures, state_with_console};
    use super::*;
    use crate::caps::FilesystemCap;
    use crate::console::Collector;
    use crate::paths::ParseTimeResolver;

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
            Wit::from(FilesystemError::Dataless),
            Wit::NotDownloaded
        ));
    }

    #[test]
    fn an_oversized_read_is_too_large() {
        assert!(matches!(
            Wit::from(FilesystemError::TooLarge(4_096)),
            Wit::TooLarge(4_096)
        ));
    }

    #[test]
    fn a_directory_is_not_a_file() {
        assert!(matches!(
            Wit::from(FilesystemError::NotRegularFile),
            Wit::NotAFile
        ));
    }

    #[test]
    fn an_io_failure_stays_io_with_its_text() {
        let error = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "pipe");
        assert!(matches!(
            Wit::from(FilesystemError::Io(error)),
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
}
