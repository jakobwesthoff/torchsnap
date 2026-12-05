// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Unpacking a verified archive into a staging directory.
//!
//! The archive has passed the signature check before it gets here, so
//! only the release key's holder can make one. The rules still refuse
//! anything that could write outside the staging directory or install
//! something other than one plain `.app` tree, so that a signing
//! mistake cannot turn into a write elsewhere on the user's disk:
//!
//! - Only regular files and directories. Symlinks, hard links, devices,
//!   FIFOs and any other entry type fail the update. GNU long-name and
//!   pax headers are consumed by `tar::Archive::entries` and never seen
//!   here.
//! - Every path component is a plain name: no `..`, no root, no prefix,
//!   no `.`.
//! - The first component is the same `*.app` directory for every entry,
//!   and that root is a directory.
//! - Modes are masked to `0o755`: no write for group and others, no
//!   setuid, setgid or sticky bit. The staged root is `0755` whatever the
//!   archive says, as the Tauri updater sets it, so every user of the Mac
//!   can start the app.
//! - The unpacked size, the decompressed stream, the number of entries and
//!   the length of each entry path are capped.
//! - The staged `Info.plist` names the signed version and an executable
//!   that exists in `Contents/MacOS/`.
//!
//! The Tauri updater instead drops the first component of every entry
//! and unpacks it without path checks; archives that pass here unpack
//! the same way there.
//!
//! On any failure the staging directory is removed.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read as _};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::str::FromStr as _;

use flate2::read::GzDecoder;
use semver::Version;
use tar::EntryType;

use torchsnap_base::error::Cause;

/// More than ten times the unpacked size of the 0.16.0 bundle.
pub const MAX_UNPACKED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    /// Not a gzip-compressed tar, or cut short.
    #[error("the archive is damaged")]
    Corrupt(#[source] io::Error),
    /// An entry breaks the allowlist rules.
    #[error("the archive layout is not allowed: {0}")]
    Layout(String),
    #[error("the archive unpacks to more than {MAX_UNPACKED_BYTES} bytes")]
    TooLarge,
    /// The unpacked tree is not the bundle the signature announced.
    #[error("the archive holds no valid app: {0}")]
    Bundle(String),
    /// A file of the unpacked bundle could not be read.
    #[error("the archive holds no valid app: {file} cannot be read")]
    BundleFile {
        file: String,
        #[source]
        source: Cause,
    },
    /// Writing to the staging directory failed.
    #[error("unpacking failed")]
    Io(#[source] io::Error),
    /// The staged root did not take the mode the app needs.
    #[error("unpacking failed: the staged app has mode {mode:o}, not 755")]
    StagedMode { mode: u32 },
}

/// Unpacks `archive` (a `.tar.gz`) into `staging`, an empty directory
/// the caller created on the app's volume, and returns the staged
/// `<staging>/<Name>.app`. `version` is the signed version the bundle
/// must carry.
pub fn extract(archive: &[u8], staging: &Path, version: &str) -> Result<PathBuf, ExtractError> {
    extract_with_limits(archive, staging, version, &LIMITS)
}

/// Bounds the work per archive and the directory modes kept until the end.
pub const MAX_ENTRIES: usize = 100_000;

/// The longest entry path, in bytes. macOS's `PATH_MAX` is 1024 for a
/// whole path, so a longer entry could not be created anyway.
pub const MAX_PATH_BYTES: usize = 1024;

/// The decompressed tar stream: the unpacked files plus headers, padding
/// and long-name records, which the `tar` crate reads into memory before
/// the entry they belong to is seen.
pub const MAX_STREAM_BYTES: u64 = MAX_UNPACKED_BYTES + 512 * 1024 * 1024;

struct Limits {
    unpacked_bytes: u64,
    stream_bytes: u64,
    entries: usize,
    path_bytes: usize,
}

const LIMITS: Limits = Limits {
    unpacked_bytes: MAX_UNPACKED_BYTES,
    stream_bytes: MAX_STREAM_BYTES,
    entries: MAX_ENTRIES,
    path_bytes: MAX_PATH_BYTES,
};

fn extract_with_limits(
    archive: &[u8],
    staging: &Path,
    version: &str,
    limits: &Limits,
) -> Result<PathBuf, ExtractError> {
    let result = unpack(archive, staging, limits).and_then(|bundle| {
        check_bundle(&bundle, version)?;
        Ok(bundle)
    });
    if result.is_err() {
        // Best effort: the error that matters is the one being returned.
        torchsnap_base::best_effort::remove_dir_all(staging);
    }
    result
}

// =========================================================
// The allowlist loop
// =========================================================

/// Hands out at most `remaining` bytes of `inner` and fails the read that
/// would go past them, noting it in `exceeded`: `tar` reports read errors
/// as its own, and the flag tells this one apart.
struct CappedStream<R> {
    inner: R,
    remaining: u64,
    exceeded: Rc<Cell<bool>>,
}

impl<R: io::Read> io::Read for CappedStream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            // At the cap: only the end of the stream may follow.
            if buf.is_empty() || self.inner.read(&mut [0_u8; 1])? == 0 {
                return Ok(0);
            }
            self.exceeded.set(true);
            return Err(io::Error::other("the decompressed archive is too large"));
        }
        let max = buf
            .len()
            .min(usize::try_from(self.remaining).unwrap_or(usize::MAX));
        let read = self.inner.read(&mut buf[..max])?;
        self.remaining -= read as u64;
        Ok(read)
    }
}

fn unpack(archive: &[u8], staging: &Path, limits: &Limits) -> Result<PathBuf, ExtractError> {
    let exceeded = Rc::new(Cell::new(false));
    let stream = CappedStream {
        inner: GzDecoder::new(archive),
        remaining: limits.stream_bytes,
        exceeded: exceeded.clone(),
    };
    unpack_stream(stream, staging, limits).map_err(|error| {
        if exceeded.get() {
            ExtractError::TooLarge
        } else {
            error
        }
    })
}

fn unpack_stream(
    stream: impl io::Read,
    staging: &Path,
    limits: &Limits,
) -> Result<PathBuf, ExtractError> {
    let limit = limits.unpacked_bytes;
    let mut archive = tar::Archive::new(stream);
    let mut root: Option<OsString> = None;
    let mut unpacked: u64 = 0;
    let mut count: usize = 0;
    // Directory modes are applied once everything is written, deepest
    // first, so a read-only directory does not block its own contents.
    let mut directory_modes: Vec<(PathBuf, u32)> = Vec::new();

    let entries = archive.entries().map_err(corrupt)?;
    for entry in entries {
        let mut entry = entry.map_err(corrupt)?;
        count += 1;
        if count > limits.entries {
            return Err(ExtractError::Layout(format!(
                "the archive has more than {} entries",
                limits.entries
            )));
        }
        let path = entry.path().map_err(corrupt)?.into_owned();
        if path.as_os_str().len() > limits.path_bytes {
            return Err(ExtractError::Layout(format!(
                "an entry path is longer than {} bytes",
                limits.path_bytes
            )));
        }
        let kind = entry.header().entry_type();
        // No write for group and others, and no setuid, setgid or sticky
        // bit.
        let mode = entry.header().mode().map_err(corrupt)? & 0o755;

        // Only plain names; anything else could leave `staging`.
        let mut names = Vec::new();
        for component in path.components() {
            match component {
                Component::Normal(name) => names.push(name.to_owned()),
                _ => {
                    return Err(ExtractError::Layout(format!(
                        "{} is not a plain relative path",
                        path.display()
                    )));
                }
            }
        }
        let Some(first) = names.first() else {
            return Err(ExtractError::Layout("an entry has an empty path".into()));
        };
        match &root {
            None => {
                if Path::new(first).extension().is_none_or(|ext| ext != "app") {
                    return Err(ExtractError::Layout(format!(
                        "{} is not inside a single top-level .app directory",
                        path.display()
                    )));
                }
                root = Some(first.clone());
            }
            Some(root) if root != first => {
                return Err(ExtractError::Layout(format!(
                    "{} is outside the top-level directory {}",
                    path.display(),
                    Path::new(root).display()
                )));
            }
            Some(_) => {}
        }

        let destination = staging.join(&path);
        match kind {
            EntryType::Directory => {
                fs::create_dir_all(&destination).map_err(io_error)?;
                directory_modes.push((destination, mode));
            }
            EntryType::Regular if names.len() == 1 => {
                return Err(ExtractError::Layout(format!(
                    "the top-level entry {} is a file",
                    path.display()
                )));
            }
            EntryType::Regular => {
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent).map_err(io_error)?;
                }
                // `create_new` refuses a second entry for the same path.
                let mut file = modes::create_new(&destination).map_err(io_error)?;
                let remaining = limit - unpacked;
                let written = io::copy(&mut (&mut entry).take(remaining + 1), &mut file)
                    .map_err(read_or_write_error)?;
                if written > remaining {
                    return Err(ExtractError::TooLarge);
                }
                unpacked += written;
                modes::set(&destination, mode).map_err(io_error)?;
            }
            other => {
                return Err(ExtractError::Layout(format!(
                    "{} is a {other:?} entry; only files and directories are allowed",
                    path.display()
                )));
            }
        }
    }

    let root = root.ok_or_else(|| ExtractError::Layout("the archive is empty".into()))?;
    let bundle = staging.join(root);
    if !fs::symlink_metadata(&bundle).map_err(io_error)?.is_dir() {
        return Err(ExtractError::Layout(
            "the top-level entry is not a directory".into(),
        ));
    }

    directory_modes.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
    for (path, mode) in directory_modes {
        modes::set(&path, mode).map_err(io_error)?;
    }
    modes::set(&bundle, 0o755).map_err(io_error)?;
    let root_mode = modes::of(&fs::metadata(&bundle).map_err(io_error)?) & 0o7777;
    if root_mode != 0o755 {
        return Err(ExtractError::StagedMode { mode: root_mode });
    }
    Ok(bundle)
}

// =========================================================
// File modes
// =========================================================

/// The modes the allowlist loop sets and checks. An app bundle is a
/// macOS artifact, and its executable bit and directory modes have no
/// meaning without Unix permissions, so elsewhere every call that would
/// set a mode fails and `extract` reports it instead of unpacking a
/// bundle that could not run.
#[cfg(unix)]
mod modes {
    use std::fs;
    use std::io;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    use std::path::Path;

    /// Creates a file that must not exist yet, readable by its owner only
    /// until `set` gives it its final mode.
    pub(super) fn create_new(path: &Path) -> io::Result<fs::File> {
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
    }

    pub(super) fn set(path: &Path, mode: u32) -> io::Result<()> {
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
    }

    pub(super) fn of(metadata: &fs::Metadata) -> u32 {
        metadata.permissions().mode()
    }
}

#[cfg(not(unix))]
mod modes {
    use std::fs;
    use std::io;
    use std::path::Path;

    pub(super) const UNSUPPORTED: &str = "unpacking an app bundle needs Unix file modes";

    pub(super) fn create_new(_path: &Path) -> io::Result<fs::File> {
        Err(io::Error::new(io::ErrorKind::Unsupported, UNSUPPORTED))
    }

    pub(super) fn set(_path: &Path, _mode: u32) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, UNSUPPORTED))
    }

    /// No file reaches the callers of `of` on this platform, as `create_new`
    /// and `set` fail first.
    pub(super) fn of(_metadata: &fs::Metadata) -> u32 {
        0
    }
}

// =========================================================
// The staged bundle
// =========================================================

fn check_bundle(bundle: &Path, version: &str) -> Result<(), ExtractError> {
    let invalid = ExtractError::Bundle;
    let plist = plist::Value::from_file(bundle.join("Contents/Info.plist")).map_err(|error| {
        ExtractError::BundleFile {
            file: "Contents/Info.plist".into(),
            source: Box::new(error),
        }
    })?;
    let dict = plist
        .as_dictionary()
        .ok_or_else(|| invalid("Info.plist is not a dictionary".into()))?;
    let string = |key: &str| {
        dict.get(key)
            .and_then(plist::Value::as_string)
            .ok_or_else(|| invalid(format!("Info.plist has no string {key}")))
    };

    let bundle_version = string("CFBundleShortVersionString")?;
    if !same_version(bundle_version, version) {
        return Err(invalid(format!(
            "the app is version {bundle_version}, the signature names {version}"
        )));
    }

    // `CFBundleExecutable` is what an installed 0.16.x app starts after
    // updating, so it has to name a file right in `Contents/MacOS/`.
    let executable = string("CFBundleExecutable")?;
    let mut components = Path::new(executable).components();
    if !matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    ) {
        return Err(invalid(format!(
            "CFBundleExecutable {executable:?} is not a file name"
        )));
    }
    let metadata =
        fs::symlink_metadata(bundle.join("Contents/MacOS").join(executable)).map_err(|error| {
            ExtractError::BundleFile {
                file: format!("executable {executable}"),
                source: Box::new(error),
            }
        })?;
    if !metadata.is_file() || modes::of(&metadata) & 0o111 == 0 {
        return Err(invalid(format!(
            "executable {executable} is not an executable file"
        )));
    }
    Ok(())
}

/// The rule `verify.rs` applies to the signed version: semver equality
/// with a leading `v` ignored, else literal equality.
fn same_version(a: &str, b: &str) -> bool {
    match (
        Version::from_str(a.trim_start_matches('v')),
        Version::from_str(b.trim_start_matches('v')),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn corrupt(error: io::Error) -> ExtractError {
    ExtractError::Corrupt(error)
}

fn io_error(error: io::Error) -> ExtractError {
    ExtractError::Io(error)
}

/// `io::copy` reports errors of both sides. Data errors come from the
/// archive, everything else from the disk.
fn read_or_write_error(error: io::Error) -> ExtractError {
    match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof => {
            corrupt(error)
        }
        _ => io_error(error),
    }
}

#[cfg(all(test, unix))]
#[path = "extract_tests.rs"]
mod tests;

/// A platform without Unix file modes cannot stage an app bundle, and
/// says so instead of unpacking one that would not run.
#[cfg(all(test, not(unix)))]
#[path = "extract_unsupported_tests.rs"]
mod unsupported_tests;
