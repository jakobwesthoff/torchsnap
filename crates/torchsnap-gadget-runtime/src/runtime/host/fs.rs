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

use crate::bindings;
use torchsnap_caps::{FileMetadata, FilesystemCapError};

use super::super::GadgetState;

// =========================================================
// From impls: Cap → WIT (outputs + errors)
// =========================================================

impl From<FilesystemCapError> for bindings::torchsnap::host::filesystem::FsError {
    fn from(e: FilesystemCapError) -> Self {
        use bindings::torchsnap::host::filesystem::FsError;
        match e {
            FilesystemCapError::PermissionDenied(msg) => FsError::PermissionDenied(msg),
            FilesystemCapError::InvalidPath(msg) => FsError::InvalidPath(msg),
            FilesystemCapError::NotFound => FsError::NotFound,
            FilesystemCapError::Io(source) => FsError::Io(source.to_string()),
            FilesystemCapError::NotAFile => FsError::NotAFile,
            FilesystemCapError::TooLarge(limit) => FsError::TooLarge(limit),
            FilesystemCapError::Dataless => FsError::NotDownloaded,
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
#[path = "fs_tests.rs"]
mod tests;
