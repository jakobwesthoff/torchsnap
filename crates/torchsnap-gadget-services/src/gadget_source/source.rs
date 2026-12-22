// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget Source Abstraction
//
// Gadgets can be loaded from two kinds of backing stores:
//
// - `DirectorySource` — a plain directory on disk, used
//   during development to avoid re-zipping on every change.
// - `ArchiveSource`   — a `.torchsnap` zip archive, used
//   in production.
//
// Both implement `GadgetSource`, which provides access to
// the parsed manifest and the raw bytes of any file within
// the gadget. The rest of the gadget system is agnostic to
// which source loaded the gadget — the source kind
// (`GadgetSourceKind`) is tracked separately by the host so
// UI surfaces (badges, uninstall availability) can reason
// about where a gadget came from.
// =========================================================

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::Context as _;

use torchsnap_base::fs_read::{self, FileReadError};

use super::path_safety::{self, PathError};
use torchsnap_gadget_manifest::{GadgetId, Manifest};

/// The lexical guard for every gadget-relative path, shared with the
/// manifest checks (`torchsnap_gadget_manifest::gadget_path`).
pub use torchsnap_gadget_manifest::gadget_path::validate_gadget_path;

// =========================================================
// GadgetSourceKind
// =========================================================

/// Tags each loaded gadget with the root it was discovered
/// from. Orthogonal to [`GadgetSource`]: the trait abstracts
/// *how* we read the gadget's files (directory vs. archive),
/// this enum records *where on the host* it came from.
///
/// The UI uses this to:
///
/// - Show a source badge next to each gadget.
/// - Gate the uninstall action to `User` only.
/// - Reject install-time ID collisions against `Builtin`,
///   `System`, and `Dev` gadgets.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GadgetSourceKind {
    /// Native Rust gadget compiled directly into the host
    /// binary (e.g. `app-torchsnap-clipboard-manager`, `app-torchsnap-launcher`). Always present;
    /// not uninstallable.
    Builtin,
    /// WASM gadget shipped inside the application bundle
    /// under `<resource_dir>/gadgets/`. Upgraded with the
    /// app; not uninstallable at runtime.
    System,
    /// WASM gadget installed by the user under
    /// `<app_data_dir>/gadgets/`. Uninstallable from the
    /// Gadgets settings panel.
    User,
    /// WASM gadget loaded from the repo-relative development
    /// path (`CARGO_MANIFEST_DIR/../../gadgets`) in debug
    /// builds. Skipped entirely in release builds.
    Dev,
}

impl GadgetSourceKind {
    /// Whether the gadget `gadget_id` loaded from this kind of root ships
    /// with the app: a native or system gadget, or a development gadget
    /// whose id `gadgets/bundled.toml` lists (`bundled_dev_ids`). A gadget
    /// of the user's directory is somebody else's, whatever its id.
    pub fn ships_with_app(self, gadget_id: &GadgetId, bundled_dev_ids: &[GadgetId]) -> bool {
        match self {
            GadgetSourceKind::Builtin | GadgetSourceKind::System => true,
            GadgetSourceKind::Dev => bundled_dev_ids.contains(gadget_id),
            GadgetSourceKind::User => false,
        }
    }
}

// =========================================================
// Size limits for files read out of a gadget
//
// A zip entry declares its own uncompressed size. The `zip` crate
// enforces that size but does not bound it: a header may claim
// gigabytes, and a deflate stream of a few kilobytes can expand to
// them. Install refuses an archive with an entry that declares more
// than its cap (`ArchiveSource::check_entries_within_caps`), and every
// read of a decompressed file still carries its own cap, for archives
// installed earlier and for directory sources.
// =========================================================

/// Largest WASM component read from an archive.
pub const MAX_WASM_BYTES: u64 = 64 * 1024 * 1024;

/// Largest file read from an archive through [`GadgetSource::read_file`]:
/// assets, migrations and data files.
pub const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

/// Largest `manifest.toml` of an archive.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

fn ensure_within_cap(path: &str, length: u64, cap: u64) -> anyhow::Result<()> {
    anyhow::ensure!(
        length <= cap,
        "gadget file `{path}` exceeds the {cap}-byte decompressed size limit"
    );
    Ok(())
}

/// Read `reader` to its end, refusing more than `cap` bytes. A failing read
/// reports `read_failure` as its context; an over-long file reports the
/// size limit alone. `declared` is the size the archive claims for the file.
fn read_capped(
    reader: &mut (impl std::io::Read + ?Sized),
    path: &str,
    cap: u64,
    declared: u64,
    read_failure: &str,
) -> anyhow::Result<Vec<u8>> {
    fs_read::read_capped(reader, cap, declared).map_err(|error| match error {
        FileReadError::Io(io) => anyhow::Error::new(io).context(read_failure.to_string()),
        other => gadget_file_error(path, other),
    })
}

/// Read `reader` to its end like [`read_capped`] without keeping the
/// bytes, so checking a file against its cap allocates nothing. Reaching
/// the end of a zip entry also makes the `zip` crate verify its CRC.
fn count_capped(
    reader: &mut (impl std::io::Read + ?Sized),
    path: &str,
    cap: u64,
    read_failure: &str,
) -> anyhow::Result<()> {
    let counted = std::io::copy(
        &mut reader.take(cap.saturating_add(1)),
        &mut std::io::sink(),
    )
    .with_context(|| read_failure.to_string())?;
    ensure_within_cap(path, counted, cap)
}

// =========================================================
// GadgetSource Trait
// =========================================================

/// A read-only view into a gadget's files, regardless of
/// whether they come from a directory or a zip archive.
pub trait GadgetSource: Send + Sync {
    /// The parsed manifest for this gadget.
    fn manifest(&self) -> &Manifest;

    /// Read the raw bytes of a file within the gadget.
    ///
    /// The `path` is relative to the gadget root (matching
    /// the paths used in `manifest.toml`).
    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>>;

    /// Read a file like [`GadgetSource::read_file`], but refuse one longer
    /// than `cap` bytes. For a caller that holds the bytes in memory and
    /// knows how large a legitimate file can be, such as an icon.
    ///
    /// The default reads the whole file first and then checks its length.
    /// [`ArchiveSource`] and [`DirectorySource`] stop reading at the cap.
    fn read_file_capped(&self, path: &str, cap: u64) -> anyhow::Result<Vec<u8>> {
        let bytes = self.read_file(path)?;
        ensure_within_cap(path, bytes.len() as u64, cap)?;
        Ok(bytes)
    }

    /// Check whether a file exists at `path` without
    /// reading its bytes.
    ///
    /// Used by the `assets::exists` host import so gadgets
    /// can probe optional assets cheaply. `path` is
    /// validated with the same `validate_gadget_path` guard
    /// as `read_file` — traversal, absolute paths, etc. are
    /// rejected as errors (not `Ok(false)`) so callers can
    /// tell "invalid path" apart from "valid path, file
    /// absent".
    ///
    /// No default impl: the directory and archive backends
    /// need different code to answer without paying the
    /// cost of a full read.
    fn file_exists(&self, path: &str) -> anyhow::Result<bool>;

    /// Read the WASM component binary.
    ///
    /// Convenience wrapper around `read_file` using the
    /// `wasm` path from the manifest.
    fn read_wasm(&self) -> anyhow::Result<Vec<u8>> {
        self.read_file(&self.manifest().gadget.wasm)
    }

    /// Run `read` on the WASM component as a stream, with the length the
    /// source states for it, so a caller can hash or send the bytes
    /// without holding them. The stream may end before that length when
    /// the file changed or the archive is damaged; the caller counts.
    ///
    /// The default reads the whole component first. [`ArchiveSource`] and
    /// [`DirectorySource`] stream it.
    fn read_wasm_with(
        &self,
        read: &mut dyn FnMut(&mut dyn std::io::Read, u64) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let bytes = self.read_wasm()?;
        read(&mut bytes.as_slice(), bytes.len() as u64)
    }

    /// Filesystem path that backs this source — the directory
    /// for `DirectorySource`, the `.torchsnap` archive file for
    /// `ArchiveSource`. Used to populate the `${gadget-archive}`
    /// substitution variable so command rules and runtime
    /// `paths::resolve` calls can refer to it.
    ///
    /// For `ArchiveSource` the returned path is the archive
    /// file itself (not its contents), so paths constructed as
    /// `${gadget-archive}/foo` will not canonicalize to a real
    /// file under it. That is correct: archive contents are
    /// reachable via `assets::read`, not via filesystem paths.
    /// Bundled-binary support (deferred — see
    /// `01KQ7Y7K3J7P8Z8YMBP0X7PGA8-support-gadget-bundled-executables.md`)
    /// will extract archives on install and update this contract.
    fn root_path(&self) -> &Path;
}

// =========================================================
// DirectorySource
// =========================================================

/// Loads a gadget from a plain directory on disk.
///
/// The directory must contain a `manifest.toml` at its root.
/// All file paths in the manifest are resolved relative to
/// this directory.
pub struct DirectorySource {
    root: PathBuf,
    manifest: Manifest,
}

impl DirectorySource {
    /// Open a gadget directory and parse its manifest.
    pub fn open(root: impl Into<PathBuf>) -> anyhow::Result<Self> {
        let root = root.into();
        let manifest_path = root.join("manifest.toml");

        // The manifest gets the same guard as every other read; the
        // root itself may be a link.
        let canonical_manifest = existing_inside_root(&root, Path::new("manifest.toml"))
            .with_context(|| format!("read the manifest at {}", manifest_path.display()))?
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .with_context(|| format!("read the manifest at {}", manifest_path.display()))?;

        let toml_source = read_directory_file(
            &canonical_manifest,
            "manifest.toml",
            MAX_MANIFEST_BYTES,
            "read manifest.toml",
        )
        .and_then(|bytes| String::from_utf8(bytes).map_err(Into::into))
        .with_context(|| format!("read the manifest at {}", manifest_path.display()))?;

        let manifest = Manifest::parse(&toml_source)
            .with_context(|| format!("parse the manifest at {}", manifest_path.display()))?;

        Ok(Self { root, manifest })
    }

    /// Resolve a gadget-relative path against the gadget
    /// root, enforcing both the lexical guard
    /// (`validate_gadget_path`) and the symlink-target guard
    /// (`existing_inside_root`). Returns the canonical path when
    /// the file exists inside the root, `Ok(None)` when it does
    /// not exist, and `Err` on every rejection.
    fn resolve_inside_root(&self, path: &str) -> anyhow::Result<Option<PathBuf>> {
        let relative = validate_gadget_path(path)?;
        existing_inside_root(&self.root, &relative)
    }
}

/// The symlink-target guard for a path in a gadget directory, via
/// the shared `path_safety::existing_under_root`: `Some` with the
/// canonical path when it exists inside `root`, `None` when it does
/// not exist, an "escapes" error when it resolves outside.
fn existing_inside_root(root: &Path, relative: &Path) -> anyhow::Result<Option<PathBuf>> {
    let root = std::path::absolute(root).context("resolve the gadget root directory")?;
    path_safety::existing_under_root(&root.join(relative), &root).map_err(|e| match e {
        PathError::EscapesRoot { .. } => anyhow::anyhow!(
            "gadget file path `{}` escapes the gadget directory",
            relative.display()
        ),
        other => anyhow::Error::new(other).context("resolve the gadget file path"),
    })
}

/// Open `canonical` for reading, which must be a regular file, and return
/// the handle with its length. `label` names the file in errors,
/// `open_failure` is the context of an I/O failure.
fn open_regular_file(
    canonical: &Path,
    label: &str,
    open_failure: &str,
) -> anyhow::Result<(std::fs::File, u64)> {
    fs_read::open_regular_file(canonical).map_err(|error| match error {
        FileReadError::Io(io) => anyhow::Error::new(io).context(open_failure.to_string()),
        other => gadget_file_error(label, other),
    })
}

/// The error a failed read of the gadget file `label` carries.
fn gadget_file_error(label: &str, error: FileReadError) -> anyhow::Error {
    match error {
        FileReadError::NotRegular => {
            anyhow::anyhow!("gadget file `{label}` is not a regular file")
        }
        FileReadError::TooLarge { limit: cap } => {
            anyhow::anyhow!("gadget file `{label}` exceeds the {cap}-byte decompressed size limit")
        }
        FileReadError::Dataless => {
            anyhow::anyhow!("gadget file `{label}` is not downloaded")
        }
        FileReadError::Io(io) => anyhow::Error::new(io),
    }
}

/// Read the regular file at the canonical path `canonical`, refusing more
/// than `cap` bytes. `label` names the file in errors, `read_failure` is the
/// context of an I/O failure. The file's length only sizes the buffer.
fn read_directory_file(
    canonical: &Path,
    label: &str,
    cap: u64,
    read_failure: &str,
) -> anyhow::Result<Vec<u8>> {
    let (mut file, declared) = open_regular_file(canonical, label, read_failure)?;
    read_capped(&mut file, label, cap, declared, read_failure)
}

impl GadgetSource for DirectorySource {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.read_file_capped(path, MAX_ASSET_BYTES)
    }

    fn read_file_capped(&self, path: &str, cap: u64) -> anyhow::Result<Vec<u8>> {
        match self.resolve_inside_root(path)? {
            Some(canonical) => read_directory_file(
                &canonical,
                path,
                cap,
                &format!("read the gadget file `{path}`"),
            ),
            // No second filesystem access: a path that did not exist
            // at the check is reported missing, never read.
            None => Err(std::io::Error::from(std::io::ErrorKind::NotFound))
                .with_context(|| format!("read the gadget file `{path}`")),
        }
    }

    fn read_wasm(&self) -> anyhow::Result<Vec<u8>> {
        self.read_file_capped(&self.manifest().gadget.wasm, MAX_WASM_BYTES)
    }

    fn read_wasm_with(
        &self,
        read: &mut dyn FnMut(&mut dyn std::io::Read, u64) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let path = &self.manifest().gadget.wasm;
        let failure = format!("read the gadget file `{path}`");
        let canonical = self
            .resolve_inside_root(path)?
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
            .with_context(|| failure.clone())?;
        let (mut file, length) = open_regular_file(&canonical, path, &failure)?;
        ensure_within_cap(path, length, MAX_WASM_BYTES)?;
        read(&mut file, length)
    }

    fn file_exists(&self, path: &str) -> anyhow::Result<bool> {
        // `resolve_inside_root` returns `None` for the
        // missing-file case; that maps straight to
        // `Ok(false)` here. Subdirectory entries resolve
        // but are not regular files, so `is_file()` weeds
        // them out — callers asking "does this asset exist"
        // want a file, not a directory.
        match self.resolve_inside_root(path)? {
            Some(canonical) => Ok(canonical.is_file()),
            None => Ok(false),
        }
    }

    fn root_path(&self) -> &Path {
        &self.root
    }
}

// =========================================================
// ArchiveSource
// =========================================================

/// Loads a gadget from a `.torchsnap` zip archive.
///
/// The archive is held open for the lifetime of the source so
/// that files (WASM binary, frontend assets, images) can be
/// read on demand without eagerly loading everything into
/// memory.
///
/// The manifest is parsed during `open()` and cached — reading
/// it does not require locking the archive.
pub struct ArchiveSource {
    /// The zip archive handle, behind a Mutex because
    /// `ZipArchive::by_name` requires `&mut self` (it seeks
    /// the underlying file).
    archive: Mutex<zip::ZipArchive<std::fs::File>>,
    manifest: Manifest,
    /// Path to the `.torchsnap` archive file on disk. Returned
    /// by `root_path()` for the `${gadget-archive}` variable
    /// substitution (see GadgetSource trait docs).
    archive_path: PathBuf,
}

impl ArchiveSource {
    /// Open a `.torchsnap` zip archive and parse its manifest.
    pub fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let file = std::fs::File::open(path)
            .with_context(|| format!("open the archive at {}", path.display()))?;

        let mut archive = zip::ZipArchive::new(file)
            .with_context(|| format!("read the zip archive at {}", path.display()))?;

        // Read and parse manifest.toml from the archive.
        let manifest = {
            let mut entry = archive.by_name("manifest.toml").with_context(|| {
                format!(
                    "archive at {} does not contain manifest.toml",
                    path.display()
                )
            })?;

            let bytes = read_capped(
                &mut entry,
                "manifest.toml",
                MAX_MANIFEST_BYTES,
                0,
                "read manifest.toml from the archive",
            )?;
            let toml_source =
                String::from_utf8(bytes).context("read manifest.toml from the archive")?;

            Manifest::parse(&toml_source).with_context(|| {
                format!("parse manifest.toml in the archive at {}", path.display())
            })?
        };

        Ok(Self {
            archive: Mutex::new(archive),
            manifest,
            archive_path: path.to_path_buf(),
        })
    }

    /// Refuse an archive whose WASM component decompresses past
    /// [`MAX_WASM_BYTES`], is missing, or fails its checksum. Install runs
    /// this on the staged copy, so a component that activation would refuse
    /// never gets installed.
    pub fn check_wasm_within_cap(&self) -> anyhow::Result<()> {
        self.check_within(&self.manifest.gadget.wasm, MAX_WASM_BYTES)
    }

    /// Refuse an archive that holds an entry declaring more than its cap:
    /// [`MAX_WASM_BYTES`] for the component, [`MAX_ASSET_BYTES`] for every
    /// other file. Install runs this on the staged copy, so no gadget gets
    /// installed that can only fail when it reads that entry.
    ///
    /// The `zip` crate stops reading an entry at the size it declares, so
    /// an entry cannot inflate past the declared size and the declared sizes
    /// are enough to judge it. Only the central directory is read, nothing
    /// is inflated. A header that declares more than the file holds is
    /// refused too: it is a malformed archive.
    pub fn check_entries_within_caps(&self) -> anyhow::Result<()> {
        let component = validate_gadget_path(&self.manifest.gadget.wasm)?;
        let component = component.to_string_lossy();
        let archive = self.archive.lock().expect("archive mutex not poisoned");

        for index in 0..archive.len() {
            let entry = archive
                .by_index_data(index)
                .context("read the archive's file list")?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().context("read the archive's file list")?;
            let cap = if name == component.as_ref() {
                MAX_WASM_BYTES
            } else {
                MAX_ASSET_BYTES
            };
            ensure_within_cap(&name, entry.size(), cap)?;
        }
        Ok(())
    }

    fn check_within(&self, path: &str, cap: u64) -> anyhow::Result<()> {
        self.with_entry(path, |entry, _declared| {
            count_capped(
                entry,
                path,
                cap,
                &format!("decompress the gadget file `{path}`"),
            )
        })
    }

    /// Run `read` on the archive entry at the gadget-relative `path`,
    /// together with the size the entry declares. The archive stays locked
    /// while `read` runs, as the entry borrows it.
    fn with_entry<T>(
        &self,
        path: &str,
        read: impl FnOnce(&mut dyn std::io::Read, u64) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        // Validate and normalize before touching the archive.
        // The guard rejects absolute / Windows / backslash /
        // NUL / traversal paths in one place; the normalized
        // output is what zip `by_name` lookups should use.
        let normalized = validate_gadget_path(path)?;
        let normalized_str = normalized.to_string_lossy();

        let mut archive = self.archive.lock().expect("archive mutex not poisoned");

        let mut entry = archive
            .by_name(&normalized_str)
            .with_context(|| format!("read the gadget file `{path}` from the archive"))?;

        let declared = entry.size();
        read(&mut entry, declared)
    }
}

impl GadgetSource for ArchiveSource {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    fn read_file(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        self.read_file_capped(path, MAX_ASSET_BYTES)
    }

    fn read_file_capped(&self, path: &str, cap: u64) -> anyhow::Result<Vec<u8>> {
        self.with_entry(path, |entry, declared| {
            read_capped(
                entry,
                path,
                cap,
                declared,
                &format!("decompress the gadget file `{path}`"),
            )
        })
    }

    fn read_wasm(&self) -> anyhow::Result<Vec<u8>> {
        self.read_file_capped(&self.manifest().gadget.wasm, MAX_WASM_BYTES)
    }

    /// The archive stays locked while `read` runs, as the entry borrows it,
    /// so this gadget's other files wait for the stream, a whole compile
    /// included.
    fn read_wasm_with(
        &self,
        read: &mut dyn FnMut(&mut dyn std::io::Read, u64) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let path = &self.manifest().gadget.wasm;
        self.with_entry(path, |entry, declared| {
            ensure_within_cap(path, declared, MAX_WASM_BYTES)?;
            read(entry, declared)
        })
    }

    fn file_exists(&self, path: &str) -> anyhow::Result<bool> {
        // Same validation contract as `read_file`: invalid
        // paths are errors, not `Ok(false)`.
        let normalized = validate_gadget_path(path)?;
        let normalized_str = normalized.to_string_lossy();

        let mut archive = self.archive.lock().expect("archive mutex not poisoned");

        // Distinguish "valid lookup, no such entry" (`Ok(false)`)
        // from genuine archive errors (propagated). The zip
        // crate's `by_name` surfaces a missing entry as
        // `ZipError::FileNotFound`; anything else (IO,
        // corruption) is a real problem for the caller.
        match archive.by_name(&normalized_str) {
            Ok(_) => Ok(true),
            Err(zip::result::ZipError::FileNotFound) => Ok(false),
            // A gadget reads this context as the start of its io-error, so
            // it keeps the sentence the gadget has always received.
            Err(e) => {
                Err(anyhow::Error::new(e).context(format!("archive lookup for `{path}` failed")))
            }
        }
    }

    fn root_path(&self) -> &Path {
        &self.archive_path
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
