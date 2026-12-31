// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Read-only access to the files the manifest's `[permissions.filesystem]`
//! allows, and the file the user picks for the gadget.
//!
//! `read` lists paths the gadget may read. `pick = true` lets the gadget
//! ask the user for one file with [`pick_file`], which resolves to a
//! [`FileReader`] for exactly that file:
//!
//! ```ignore
//! use torchsnap_gadget_sdk::filesystem;
//!
//! if let Some(picked) = filesystem::pick_file(&["txt", "gz"]).await? {
//!     let head = picked.reader.read_at(0, 4096)?;
//!     debug!(name = picked.name.as_str(), size = picked.size; "file picked");
//! }
//! ```

use crate::executor::{RequestError, awaited, settled};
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
    ///         FsError::Denied(_) => "denied",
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
        /// The path is not covered by the manifest's allowlist, or it lies in
        /// Torchsnap's own folders.
        Denied(path: String) => "path not permitted: {path}",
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

wit_error! {
    mirrors wit::PickError;
    /// Why a pick gave no file. A cancelled panel is no error: the pick
    /// resolves to `None`.
    ///
    /// A later host may name another reason, so a gadget's `match` needs an
    /// arm for the rest.
    #[non_exhaustive]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum PickError {
        /// The user chose a file the gadget did not ask for. The text is a
        /// sentence to show, such as `notes.pdf is not a .txt or .gz file`.
        WrongExtension(why: String) => "{why}",
        /// No panel could be shown, or the chosen file cannot be opened.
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
    pub modified_unix_ms: i64,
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

/// An open file, read in parts: a file that the whole-file [`read`] refuses
/// as too large can be read this way. It holds the file itself, so a rename
/// over its path does not change what it reads. It closes when it drops and
/// when the instance ends, and a gadget holds at most 8 at a time.
pub struct FileReader {
    inner: crate::imports::filesystem::FileReader,
}

impl FileReader {
    /// The length of the file when it was opened.
    pub fn size_bytes(&self) -> u64 {
        self.inner.size_bytes()
    }

    /// The modification time of the file when it was opened, as Unix epoch
    /// milliseconds. With the size, it tells a gadget that a file is not the
    /// one it read before.
    pub fn modified_unix_ms(&self) -> i64 {
        self.inner.modified_unix_ms()
    }

    /// Up to `max_bytes` bytes from `offset`. Fewer only at the end of the
    /// file, and none at or past it. A `max_bytes` over 16 MiB fails with
    /// [`FsError::TooLarge`], which carries that limit.
    pub fn read_at(&self, offset: u64, max_bytes: u32) -> Result<Vec<u8>, FsError> {
        self.inner.read_at(offset, max_bytes).map_err(Into::into)
    }
}

/// Open the file at `path` for reading in parts. The allowlist, the
/// canonical match, the refusal to follow a symlink and the rule that the
/// path names a regular file are those of [`read`]; the file's length is no
/// limit. Fails with [`FsError::Other`] while 8 readers are open.
pub fn open_read(path: &str) -> Result<FileReader, FsError> {
    crate::imports::filesystem::open_read(path)
        .map(|inner| FileReader { inner })
        .map_err(Into::into)
}

/// The file the user chose in the system's file panel.
#[non_exhaustive]
pub struct PickedFile {
    /// The name of the file without its directory.
    pub name: String,
    /// The length of the file when it was opened.
    pub size: u64,
    /// A reader for exactly this file. It grants nothing else and lives as
    /// long as any other [`FileReader`].
    pub reader: FileReader,
}

impl From<crate::imports::filesystem::PickedFile> for PickedFile {
    fn from(picked: crate::imports::filesystem::PickedFile) -> Self {
        let reader = FileReader {
            inner: picked.reader,
        };
        Self {
            name: picked.name,
            size: reader.size_bytes(),
            reader,
        }
    }
}

/// Ask the user for a file and wait for the answer, inside a task
/// (`Cmd::task`, `Cmd::run`). The system's file panel lists all files, so
/// the host checks the last extension of the choice against `extensions`
/// (lowercase, without a dot, compared without regard to case: `de-en.txt.gz`
/// has `gz`) and answers [`PickError::WrongExtension`] for another one. An
/// empty list takes any file.
///
/// Resolves to `None` when the user cancels the panel. The gadget's other
/// calls run while the panel is open. Needs `[permissions.filesystem]
/// pick = true`.
///
/// One panel is open at a time: a second pick while the first panel is on
/// screen is [`RequestError::Rejected`] holding
/// [`StartError::Busy`](crate::StartError::Busy). That holds when the
/// gadget dropped the first request, since the host cannot close a panel:
/// the panel stays until the user answers it.
pub async fn pick_file(extensions: &[&str]) -> Result<Option<PickedFile>, RequestError<PickError>> {
    let extensions: Vec<String> = extensions
        .iter()
        .map(|&extension| extension.to_owned())
        .collect();
    let started = crate::imports::filesystem::start_pick_file(&extensions);
    settled(awaited::<Result<Option<PickedFile>, PickError>>(started).await)
}

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
