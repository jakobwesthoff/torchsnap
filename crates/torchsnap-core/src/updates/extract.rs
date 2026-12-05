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

use crate::error::Cause;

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
        crate::best_effort::remove_dir_all(staging);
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
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use tar::EntryType;

    use super::*;
    use crate::updates::testkit::{
        RawEntry, bundle_archive, bundle_entries, gzip, info_plist, tar_bytes,
    };

    /// A fresh staging directory inside a scratch directory, so tests can
    /// check that the staging directory itself is gone after a failure
    /// and that nothing landed beside it.
    struct Scratch {
        root: tempfile::TempDir,
    }

    impl Scratch {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            std::fs::create_dir(root.path().join("staging")).unwrap();
            Self { root }
        }

        fn staging(&self) -> PathBuf {
            self.root.path().join("staging")
        }

        /// Everything in the scratch directory besides `staging`.
        fn strays(&self) -> Vec<PathBuf> {
            std::fs::read_dir(self.root.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| *path != self.staging())
                .collect()
        }
    }

    fn mode(path: &Path) -> u32 {
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o7777
    }

    /// Runs `extract` on `entries` and asserts it fails, leaves no
    /// staging directory and writes nothing next to it.
    fn assert_rejected(entries: Vec<RawEntry>) -> ExtractError {
        let scratch = Scratch::new();
        let archive = gzip(&tar_bytes(&entries));
        let error = extract(&archive, &scratch.staging(), "0.17.0")
            .expect_err("the archive must be rejected");
        assert!(!scratch.staging().exists(), "staging must be removed");
        assert_eq!(scratch.strays(), Vec::<PathBuf>::new());
        error
    }

    fn with(mut entries: Vec<RawEntry>, extra: RawEntry) -> Vec<RawEntry> {
        entries.push(extra);
        entries
    }

    // =========================================================
    // A well-formed bundle
    // =========================================================

    #[test]
    fn unpacks_a_bundle_and_returns_its_path() {
        let scratch = Scratch::new();
        let staged = extract(&bundle_archive("0.17.0"), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(staged, scratch.staging().join("Torchsnap.app"));
        assert_eq!(
            std::fs::read(staged.join("Contents/MacOS/torchsnap")).unwrap(),
            b"#!binary"
        );
        assert_eq!(mode(&staged), 0o755);
        assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
        assert_eq!(mode(&staged.join("Contents/Info.plist")), 0o644);
    }

    #[test]
    fn staged_root_is_0755_whatever_the_archive_says() {
        let mut entries = bundle_entries("0.17.0");
        entries[0].mode = 0o700;
        let scratch = Scratch::new();
        let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(mode(&staged), 0o755);
    }

    #[test]
    fn masks_setuid_setgid_and_sticky_bits() {
        let mut entries = bundle_entries("0.17.0");
        entries[4].mode = 0o6755;
        entries[3].mode = 0o1755;
        let scratch = Scratch::new();
        let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
        assert_eq!(mode(&staged.join("Contents/MacOS")), 0o755);
    }

    #[test]
    fn masks_group_and_world_write_bits() {
        let mut entries = bundle_entries("0.17.0");
        entries[1].mode = 0o777;
        entries[2].mode = 0o666;
        entries[4].mode = 0o777;
        let scratch = Scratch::new();
        let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(mode(&staged.join("Contents")), 0o755);
        assert_eq!(mode(&staged.join("Contents/Info.plist")), 0o644);
        assert_eq!(mode(&staged.join("Contents/MacOS/torchsnap")), 0o755);
    }

    #[test]
    fn applies_read_only_directory_modes_after_their_contents() {
        let mut entries = bundle_entries("0.17.0");
        entries[3].mode = 0o555;
        let scratch = Scratch::new();
        let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(mode(&staged.join("Contents/MacOS")), 0o555);
        assert!(staged.join("Contents/MacOS/torchsnap").is_file());
        // Let the temp dir clean up.
        std::fs::set_permissions(
            staged.join("Contents/MacOS"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }

    #[test]
    fn creates_parents_missing_from_the_archive() {
        let entries = vec![
            RawEntry::dir("Torchsnap.app"),
            RawEntry::file(
                "Torchsnap.app/Contents/Info.plist",
                0o644,
                &info_plist("0.17.0", "torchsnap"),
            ),
            RawEntry::file("Torchsnap.app/Contents/MacOS/torchsnap", 0o755, b"bin"),
        ];
        let scratch = Scratch::new();
        let staged = extract(&gzip(&tar_bytes(&entries)), &scratch.staging(), "0.17.0").unwrap();
        assert!(staged.join("Contents/MacOS/torchsnap").is_file());
    }

    #[test]
    fn reads_gnu_long_names() {
        let long_dir = format!("Torchsnap.app/Contents/Resources/{}", "a".repeat(120));
        let mut builder = tar::Builder::new(Vec::new());
        builder
            .append_data(
                &mut tar_header(EntryType::Directory, 0o755, 0),
                &long_dir,
                std::io::empty(),
            )
            .unwrap();
        builder
            .append_data(
                &mut tar_header(EntryType::Regular, 0o644, 4),
                format!("{long_dir}/file"),
                &b"data"[..],
            )
            .unwrap();
        let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
        // Drop the two end-of-archive blocks, then append the long entries.
        bytes.truncate(bytes.len() - 1024);
        bytes.extend(builder.into_inner().unwrap());
        let scratch = Scratch::new();
        let staged = extract(&gzip(&bytes), &scratch.staging(), "0.17.0").unwrap();
        assert_eq!(
            std::fs::read(scratch.staging().join(&long_dir).join("file")).unwrap(),
            b"data"
        );
        assert!(staged.is_dir());
    }

    fn tar_header(kind: EntryType, mode: u32, size: u64) -> tar::Header {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_mode(mode);
        header.set_size(size);
        header
    }

    // =========================================================
    // Rejected layouts (release plan 9.7)
    // =========================================================

    #[test]
    fn rejects_a_parent_dir_component() {
        let error = assert_rejected(with(
            bundle_entries("0.17.0"),
            RawEntry::file("Torchsnap.app/../evil", 0o644, b"x"),
        ));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_leading_parent_dir() {
        let error = assert_rejected(vec![RawEntry::file("../evil", 0o644, b"x")]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_an_absolute_entry() {
        let target = std::env::temp_dir().join(format!("torchsnap-evil-{}", std::process::id()));
        let error = assert_rejected(with(
            bundle_entries("0.17.0"),
            RawEntry::file(target.to_str().unwrap(), 0o644, b"x"),
        ));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
        assert!(!target.exists());
    }

    #[test]
    fn rejects_a_current_dir_component() {
        let error = assert_rejected(vec![RawEntry::dir("./Torchsnap.app")]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_symlink_to_root() {
        let error = assert_rejected(with(
            bundle_entries("0.17.0"),
            RawEntry::symlink("Torchsnap.app/Contents/Resources", "/"),
        ));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_symlink_inside_the_bundle() {
        let error = assert_rejected(with(
            bundle_entries("0.17.0"),
            RawEntry::symlink("Torchsnap.app/Contents/current", "MacOS"),
        ));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_hard_link() {
        let mut link = RawEntry::file("Torchsnap.app/Contents/copy", 0o644, b"");
        link.kind = EntryType::Link;
        link.link = Some("Torchsnap.app/Contents/Info.plist".into());
        let error = assert_rejected(with(bundle_entries("0.17.0"), link));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_fifo() {
        let mut fifo = RawEntry::file("Torchsnap.app/Contents/pipe", 0o644, b"");
        fifo.kind = EntryType::Fifo;
        let error = assert_rejected(with(bundle_entries("0.17.0"), fifo));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_two_top_level_directories() {
        let error = assert_rejected(with(bundle_entries("0.17.0"), RawEntry::dir("Other.app")));
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_flat_archive() {
        // The layout an old client would mangle: it drops the first
        // component of every entry.
        let error = assert_rejected(vec![
            RawEntry::dir("Contents"),
            RawEntry::file(
                "Contents/Info.plist",
                0o644,
                &info_plist("0.17.0", "torchsnap"),
            ),
        ]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_root_that_is_not_an_app() {
        let error = assert_rejected(vec![
            RawEntry::dir("Torchsnap"),
            RawEntry::dir("Torchsnap/Contents"),
        ]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_root_that_is_a_file() {
        let error = assert_rejected(vec![RawEntry::file("Torchsnap.app", 0o755, b"x")]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    #[test]
    fn rejects_a_duplicate_file() {
        let error = assert_rejected(with(
            bundle_entries("0.17.0"),
            RawEntry::file("Torchsnap.app/Contents/MacOS/torchsnap", 0o755, b"again"),
        ));
        assert!(matches!(error, ExtractError::Io(_)), "{error:?}");
    }

    #[test]
    fn rejects_an_empty_archive() {
        let error = assert_rejected(vec![]);
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
    }

    // =========================================================
    // Rejected content
    // =========================================================

    #[test]
    fn rejects_a_plist_version_that_differs_from_the_signed_one() {
        let error = assert_rejected(bundle_entries("0.16.0"));
        assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
    }

    #[test]
    fn accepts_a_plist_version_with_a_leading_v() {
        let scratch = Scratch::new();
        let staged = extract(&bundle_archive("0.17.0"), &scratch.staging(), "v0.17.0");
        assert!(staged.is_ok(), "{staged:?}");
    }

    #[test]
    fn rejects_a_bundle_without_info_plist() {
        let mut entries = bundle_entries("0.17.0");
        entries.remove(2);
        let error = assert_rejected(entries);
        assert!(
            matches!(&error, ExtractError::BundleFile { file, .. } if file == "Contents/Info.plist"),
            "{error:?}"
        );
        assert!(crate::error::find_source::<plist::Error>(&error).is_some());
    }

    #[test]
    fn rejects_a_missing_executable() {
        let mut entries = bundle_entries("0.17.0");
        entries.remove(4);
        let error = assert_rejected(entries);
        assert!(
            matches!(&error, ExtractError::BundleFile { file, .. } if file == "executable torchsnap"),
            "{error:?}"
        );
        let io =
            crate::error::find_source::<io::Error>(&error).expect("the io error is the source");
        assert_eq!(io.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn rejects_an_executable_without_execute_permission() {
        let mut entries = bundle_entries("0.17.0");
        entries[4].mode = 0o644;
        let error = assert_rejected(entries);
        assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
    }

    #[test]
    fn rejects_an_executable_name_with_a_path() {
        let mut entries = bundle_entries("0.17.0");
        entries[2] = RawEntry::file(
            "Torchsnap.app/Contents/Info.plist",
            0o644,
            &info_plist("0.17.0", "../MacOS/torchsnap"),
        );
        let error = assert_rejected(entries);
        assert!(matches!(error, ExtractError::Bundle(_)), "{error:?}");
    }

    // =========================================================
    // Broken archives
    // =========================================================

    #[test]
    fn rejects_a_truncated_gzip() {
        let scratch = Scratch::new();
        let archive = bundle_archive("0.17.0");
        let error = extract(&archive[..archive.len() / 2], &scratch.staging(), "0.17.0")
            .expect_err("half an archive must fail");
        assert!(matches!(error, ExtractError::Corrupt(_)), "{error:?}");
        assert!(!scratch.staging().exists());
    }

    #[test]
    fn rejects_bytes_that_are_not_gzip() {
        let scratch = Scratch::new();
        let error =
            extract(b"PK\x03\x04 a zip", &scratch.staging(), "0.17.0").expect_err("not a gzip");
        assert!(matches!(error, ExtractError::Corrupt(_)), "{error:?}");
        assert!(!scratch.staging().exists());
    }

    #[test]
    fn rejects_an_archive_that_unpacks_beyond_the_limit() {
        let scratch = Scratch::new();
        let mut entries = bundle_entries("0.17.0");
        entries.push(RawEntry::file(
            "Torchsnap.app/Contents/Resources.bin",
            0o644,
            &vec![0_u8; 4096],
        ));
        let error = extract_with_limits(
            &gzip(&tar_bytes(&entries)),
            &scratch.staging(),
            "0.17.0",
            &Limits {
                unpacked_bytes: 4000,
                ..LIMITS
            },
        )
        .expect_err("4 KiB of zeros exceed a 4000-byte limit");
        assert!(matches!(error, ExtractError::TooLarge), "{error:?}");
        assert!(!scratch.staging().exists());
    }

    /// A GNU long-name record is read into memory before its entry is
    /// seen, so only the cap on the decompressed stream bounds it.
    #[test]
    fn rejects_a_stream_that_decompresses_beyond_the_cap() {
        let scratch = Scratch::new();
        let mut builder = tar::Builder::new(Vec::new());
        builder
            .append_data(
                &mut tar_header(EntryType::Regular, 0o644, 1),
                format!("Torchsnap.app/{}", "a".repeat(64 * 1024)),
                &b"x"[..],
            )
            .unwrap();
        let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
        bytes.truncate(bytes.len() - 1024);
        bytes.extend(builder.into_inner().unwrap());
        let error = extract_with_limits(
            &gzip(&bytes),
            &scratch.staging(),
            "0.17.0",
            &Limits {
                stream_bytes: 32 * 1024,
                ..LIMITS
            },
        )
        .expect_err("64 KiB of name exceed a 32 KiB stream");
        assert!(matches!(error, ExtractError::TooLarge), "{error:?}");
        assert!(!scratch.staging().exists());
    }

    #[test]
    fn rejects_more_entries_than_the_cap() {
        let scratch = Scratch::new();
        let mut entries = bundle_entries("0.17.0");
        for index in 0..3 {
            entries.push(RawEntry::file(
                &format!("Torchsnap.app/Contents/extra-{index}"),
                0o644,
                b"x",
            ));
        }
        let error = extract_with_limits(
            &gzip(&tar_bytes(&entries)),
            &scratch.staging(),
            "0.17.0",
            &Limits {
                entries: 7,
                ..LIMITS
            },
        )
        .expect_err("8 entries exceed a cap of 7");
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
        assert!(!scratch.staging().exists());
    }

    #[test]
    fn accepts_exactly_the_entry_cap() {
        let scratch = Scratch::new();
        let entries = bundle_entries("0.17.0");
        let count = entries.len();
        let staged = extract_with_limits(
            &gzip(&tar_bytes(&entries)),
            &scratch.staging(),
            "0.17.0",
            &Limits {
                entries: count,
                ..LIMITS
            },
        );
        assert!(staged.is_ok(), "{staged:?}");
    }

    #[test]
    fn rejects_a_path_longer_than_the_cap() {
        let long = format!("Torchsnap.app/Contents/{}", "a".repeat(MAX_PATH_BYTES));
        let mut builder = tar::Builder::new(Vec::new());
        builder
            .append_data(
                &mut tar_header(EntryType::Regular, 0o644, 1),
                &long,
                &b"x"[..],
            )
            .unwrap();
        let mut bytes = tar_bytes(&bundle_entries("0.17.0"));
        bytes.truncate(bytes.len() - 1024);
        bytes.extend(builder.into_inner().unwrap());
        let scratch = Scratch::new();
        let error = extract(&gzip(&bytes), &scratch.staging(), "0.17.0")
            .expect_err("the path is longer than the cap");
        assert!(matches!(error, ExtractError::Layout(_)), "{error:?}");
        assert!(!scratch.staging().exists());
        assert_eq!(scratch.strays(), Vec::<PathBuf>::new());
    }

    // =========================================================
    // The real release archive
    // =========================================================

    /// Unpacks the real 0.16.0 archive. Run with
    /// `TORCHSNAP_REAL_UPDATE_ARCHIVE=<path to Torchsnap.app.tar.gz>
    /// cargo test -p torchsnap-core real_0_16_0_archive -- --ignored`.
    #[test]
    #[ignore = "needs the real 0.16.0 archive on disk"]
    fn real_0_16_0_archive_unpacks_under_the_allowlist() {
        let path = std::env::var("TORCHSNAP_REAL_UPDATE_ARCHIVE")
            .expect("TORCHSNAP_REAL_UPDATE_ARCHIVE names the archive");
        let archive = std::fs::read(path).unwrap();
        let scratch = Scratch::new();
        let staged = extract(&archive, &scratch.staging(), "0.16.0").unwrap();
        assert_eq!(mode(&staged), 0o755);
        assert!(staged.join("Contents/MacOS/torchsnap").is_file());
    }
}

/// A platform without Unix file modes cannot stage an app bundle, and
/// says so instead of unpacking one that would not run.
#[cfg(all(test, not(unix)))]
mod unsupported_tests {
    use super::*;
    use crate::updates::testkit::bundle_archive;

    #[test]
    fn extracting_reports_that_unix_file_modes_are_missing() {
        let scratch = tempfile::tempdir().unwrap();
        let staging = scratch.path().join("staging");
        fs::create_dir(&staging).unwrap();

        let error = extract(&bundle_archive("0.17.0"), &staging, "0.17.0")
            .expect_err("no file can be given its mode");

        let ExtractError::Io(io) = &error else {
            panic!("expected an io error, got {error:?}");
        };
        assert_eq!(io.kind(), io::ErrorKind::Unsupported);
        assert_eq!(io.to_string(), modes::UNSUPPORTED);
    }
}
