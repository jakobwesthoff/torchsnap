// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Read-only access to the files the manifest's `[permissions.filesystem]`
//! allows.

use crate::torchsnap::host::filesystem as wit;

wit_error! {
    mirrors wit::FsError;
    /// Why a file call failed.
    ///
    /// A later host may name another reason, so a gadget's `match` needs an
    /// arm for the rest. This lists every case and still does not compile,
    /// since the enum is `#[non_exhaustive]` (error E0004):
    ///
    /// ```compile_fail
    /// use torchsnap_gadget_sdk::filesystem::FsError;
    ///
    /// fn name(error: FsError) -> &'static str {
    ///     match error {
    ///         FsError::PermissionDenied(_) => "permission-denied",
    ///         FsError::InvalidPath(_) => "invalid-path",
    ///         FsError::NotFound => "not-found",
    ///         FsError::NotDownloaded => "not-downloaded",
    ///         FsError::TooLarge(_) => "too-large",
    ///         FsError::NotAFile => "not-a-file",
    ///         FsError::Io(_) => "io",
    ///         FsError::Other(_) => "other",
    ///     }
    /// }
    /// ```
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum FsError {
        /// The path is not covered by the manifest's allowlist.
        PermissionDenied(path: String) => "path not permitted: {path}",
        /// The path is empty, relative, or has `..`, `.` or `//` segments.
        InvalidPath(why: String) => "invalid path: {why}",
        /// No such file.
        NotFound => "not found",
        /// The file is in iCloud and not on this Mac. Only a view's call gets
        /// this; any other call waits for the download.
        NotDownloaded => "the file is in iCloud and not downloaded; read it in a task of the gadget, which a view starts through to_gadget",
        /// The file is longer than the host reads. The number is the limit in
        /// bytes.
        TooLarge(limit: u64) => "the file is longer than the {limit}-byte read limit",
        /// The path names a directory, a FIFO or a device.
        NotAFile => "not a regular file",
        /// The filesystem layer failed. The text is its diagnostic.
        Io(why: String) => "io error: {why}",
        /// A failure no case above names.
        Other(why: String) => "{why}",
    }
}

/// What the host knows about a file.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMetadata {
    /// The length in bytes.
    pub size_bytes: u64,
    /// The modification time as Unix epoch milliseconds.
    pub modified_unix_ms: u64,
    /// Whether the path itself is a symlink, looked at before it is
    /// resolved.
    pub is_symlink: bool,
}

impl From<wit::FileMetadata> for FileMetadata {
    fn from(metadata: wit::FileMetadata) -> Self {
        Self {
            size_bytes: metadata.size_bytes,
            modified_unix_ms: metadata.modified_unix_ms,
            is_symlink: metadata.is_symlink,
        }
    }
}

/// The contents of the file at `path`.
pub fn read(path: &str) -> Result<Vec<u8>, FsError> {
    crate::imports::filesystem::read(path).map_err(Into::into)
}

/// Whether the gadget may read `path` and the file is there. Every
/// failure reads as `false`, so a gadget can walk a list of candidates.
pub fn exists(path: &str) -> bool {
    crate::imports::filesystem::exists(path)
}

/// The metadata of the file at `path`.
pub fn metadata(path: &str) -> Result<FileMetadata, FsError> {
    crate::imports::filesystem::metadata(path)
        .map(Into::into)
        .map_err(Into::into)
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
