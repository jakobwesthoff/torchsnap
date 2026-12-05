// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Read-only access to the files the manifest's `[permissions.filesystem]`
//! allows.

use std::fmt;

use crate::torchsnap::host::filesystem as wit;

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
    PermissionDenied(String),
    /// The path is empty, relative, or has `..`, `.` or `//` segments.
    InvalidPath(String),
    /// No such file.
    NotFound,
    /// The file is in iCloud and not on this Mac. Only a view's call gets
    /// this; any other call waits for the download.
    NotDownloaded,
    /// The file is longer than the host reads. The number is the limit in
    /// bytes.
    TooLarge(u64),
    /// The path names a directory, a FIFO or a device.
    NotAFile,
    /// The filesystem layer failed. The text is its diagnostic.
    Io(String),
    /// A failure no case above names.
    Other(String),
}

impl From<wit::FsError> for FsError {
    fn from(error: wit::FsError) -> Self {
        match error {
            wit::FsError::PermissionDenied(why) => Self::PermissionDenied(why),
            wit::FsError::InvalidPath(why) => Self::InvalidPath(why),
            wit::FsError::NotFound => Self::NotFound,
            wit::FsError::NotDownloaded => Self::NotDownloaded,
            wit::FsError::TooLarge(limit) => Self::TooLarge(limit),
            wit::FsError::NotAFile => Self::NotAFile,
            wit::FsError::Io(why) => Self::Io(why),
            wit::FsError::Other(why) => Self::Other(why),
        }
    }
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(path) => write!(f, "path not permitted: {path}"),
            Self::InvalidPath(why) => write!(f, "invalid path: {why}"),
            Self::NotFound => f.write_str("not found"),
            Self::NotDownloaded => f.write_str(
                "the file is in iCloud and not downloaded; read it in a task of the gadget, which a view starts through to_gadget",
            ),
            Self::TooLarge(limit) => {
                write!(f, "the file is longer than the {limit}-byte read limit")
            }
            Self::NotAFile => f.write_str("not a regular file"),
            Self::Io(why) => write!(f, "io error: {why}"),
            Self::Other(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for FsError {}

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
mod tests {
    use super::*;
    use crate::torchsnap::host::filesystem::FsError as Wit;

    #[test]
    fn each_case_of_the_host_error_arrives_as_its_own() {
        let cases = [
            (
                Wit::PermissionDenied("a".into()),
                FsError::PermissionDenied("a".into()),
            ),
            (
                Wit::InvalidPath("b".into()),
                FsError::InvalidPath("b".into()),
            ),
            (Wit::NotFound, FsError::NotFound),
            (Wit::NotDownloaded, FsError::NotDownloaded),
            (Wit::TooLarge(7), FsError::TooLarge(7)),
            (Wit::NotAFile, FsError::NotAFile),
            (Wit::Io("c".into()), FsError::Io("c".into())),
            (Wit::Other("d".into()), FsError::Other("d".into())),
        ];
        for (wit, expected) in cases {
            assert_eq!(FsError::from(wit), expected);
        }
    }

    #[test]
    fn a_file_that_is_not_downloaded_tells_the_gadget_what_to_do() {
        let text = FsError::NotDownloaded.to_string();
        assert!(text.contains("iCloud"), "{text}");
        assert!(text.contains("task of the gadget"), "{text}");
        assert!(text.contains("to_gadget"), "{text}");
    }

    #[test]
    fn the_other_errors_name_their_case() {
        assert_eq!(
            FsError::TooLarge(16).to_string(),
            "the file is longer than the 16-byte read limit"
        );
        assert_eq!(FsError::NotAFile.to_string(), "not a regular file");
        assert_eq!(FsError::NotFound.to_string(), "not found");
    }

    #[test]
    fn the_calls_reach_the_fakes_and_the_metadata_is_the_sdks() {
        let fakes = crate::testing::fakes();
        fakes.put_file("/tree/a", b"abc");
        assert_eq!(read("/tree/a").expect("reads"), b"abc");
        assert!(exists("/tree/a"));
        let metadata = metadata("/tree/a").expect("measured");
        assert_eq!(metadata.size_bytes, 3);
        assert!(!metadata.is_symlink);
        assert!(matches!(read("/tree/none"), Err(FsError::NotFound)));
    }
}
