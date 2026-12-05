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

use super::manifest::Manifest;
use super::path_safety::{self, PathError};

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
///
/// Serialized as lowercase strings (`builtin`, `system`,
/// `user`, `dev`) across the Tauri IPC boundary.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GadgetSourceKind {
    /// Native Rust gadget compiled directly into the host
    /// binary (e.g. `clipboard`, `bangs`). Always present;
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
pub(crate) const MAX_WASM_BYTES: u64 = 64 * 1024 * 1024;

/// Largest file read from an archive through [`GadgetSource::read_file`]:
/// assets, migrations and data files.
pub(crate) const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

/// Largest `manifest.toml` of an archive.
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

fn ensure_within_cap(path: &str, length: u64, cap: u64) -> anyhow::Result<()> {
    anyhow::ensure!(
        length <= cap,
        "gadget file `{path}` exceeds the {cap}-byte decompressed size limit"
    );
    Ok(())
}

/// Most bytes reserved before a read starts. A larger file grows its
/// buffer while it is read.
const MAX_INITIAL_RESERVATION_BYTES: u64 = 1024 * 1024;

/// How many bytes to reserve before reading an entry that declares
/// `declared` bytes under a limit of `cap`. The declared size is the
/// archive's own claim, so it only ever lowers the reservation, and the
/// reservation stops at [`MAX_INITIAL_RESERVATION_BYTES`] and at one byte
/// past the cap, the room for the sentinel that shows a file is too long.
/// A claim of gigabytes over a few real bytes therefore does not leave a
/// buffer of that size behind.
fn initial_capacity(declared: u64, cap: u64) -> usize {
    let limit = cap.saturating_add(1).min(MAX_INITIAL_RESERVATION_BYTES);
    usize::try_from(declared.min(limit)).unwrap_or(usize::MAX)
}

/// Read `reader` to its end, refusing more than `cap` bytes. The read
/// stops one byte past the cap, so a deflate bomb never gets to fill
/// memory. `declared` is the size the archive claims for the file, used
/// only to reserve the start of the buffer. A failing read
/// reports `read_failure` as its context; an over-long file reports the
/// size limit alone.
fn read_capped(
    reader: &mut (impl std::io::Read + ?Sized),
    path: &str,
    cap: u64,
    declared: u64,
    read_failure: &str,
) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(initial_capacity(declared, cap));
    reader
        .take(cap.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| read_failure.to_string())?;
    ensure_within_cap(path, bytes.len() as u64, cap)?;
    Ok(bytes)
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
/// the handle with its length. Opening a FIFO for reading blocks until a
/// writer shows up, so the type is checked before the open. The open itself
/// is non-blocking, and the handle's type is checked again, which covers a
/// file swapped for a FIFO in between. `canonical` holds no symlink, so one
/// at its last component is a swap after resolution and is not followed.
fn open_regular_file(
    canonical: &Path,
    label: &str,
    open_failure: &str,
) -> anyhow::Result<(std::fs::File, u64)> {
    let kind = std::fs::metadata(canonical).with_context(|| open_failure.to_string())?;
    anyhow::ensure!(kind.is_file(), not_a_regular_file(label));

    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = options
        .open(canonical)
        .with_context(|| open_failure.to_string())?;
    let length = regular_length(&file, label, open_failure)?;
    Ok((file, length))
}

/// The length of the file behind `file`, which must be a regular file.
fn regular_length(file: &std::fs::File, label: &str, failure: &str) -> anyhow::Result<u64> {
    let opened = file.metadata().with_context(|| failure.to_string())?;
    anyhow::ensure!(opened.is_file(), not_a_regular_file(label));
    Ok(opened.len())
}

fn not_a_regular_file(label: &str) -> anyhow::Error {
    anyhow::anyhow!("gadget file `{label}` is not a regular file")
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
// Path Normalization
// =========================================================

/// Normalize a path by resolving `.` and `..` components
/// lexically (without hitting the filesystem). This is used
/// as a fallback when `canonicalize()` fails because the
/// target file doesn't exist — we still need to detect
/// traversal attempts.
fn normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;

    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                result.pop();
            }
            Component::CurDir => {}
            other => result.push(other),
        }
    }
    result
}

// =========================================================
// Gadget Path Guard
//
// Single lexical validator for every user-supplied path
// inside a gadget — manifest-referenced files (wasm, icon,
// migrations, frontend bundles/CSS) and every argument to
// `read_file()`.
//
// A manifest that says `launcher-bundle = "../../.ssh/id_rsa"`
// would otherwise get the host to read an arbitrary file and
// hand the bytes back as a "frontend bundle". The host would
// gladly serve that to the webview via the gadget protocol.
// The WIT sandbox does not cover this path because the read
// happens host-side before anything reaches the guest.
//
// Applied at two layers:
//
// 1. **Manifest parse** — every path field in `manifest.toml`
//    is validated before the gadget is considered loadable.
//    This is the primary gate.
// 2. **Read boundary** — both `DirectorySource::read_file` and
//    `ArchiveSource::read_file` re-validate their `path`
//    argument. Defense-in-depth against a host bug that ever
//    forwards an unvalidated path to the source layer.
//
// Rules the guard enforces:
//
// - Non-empty.
// - No NUL bytes (defensive against embedded-null path
//   truncation surprises on some platforms).
// - No backslashes — paths inside a gadget are always
//   forward-slash, regardless of host OS. Archives use the
//   zip spec (forward-slash), directory manifests are
//   cross-platform by policy.
// - Not an absolute POSIX path (leading `/`).
// - Not a Windows absolute path (`C:\…`, `\\…`). This guard
//   fires even on macOS/Linux so a Windows-targeted malicious
//   gadget still gets rejected before reaching platform-
//   specific code.
// - After lexically resolving `..` and `.` segments, the
//   running depth never goes below zero (i.e. the path never
//   escapes the gadget root).
//
// Returns the lexically normalized path for callers that want
// to use it as a filesystem-side key. The unnormalized input
// is still carried in error messages to help gadget authors
// debug rejections.
// =========================================================

/// Validate that `path` is a safe, gadget-relative path.
/// Returns the lexically normalized form on success. See the
/// module-level "Gadget Path Guard" comment for the full list
/// of rules.
pub(crate) fn validate_gadget_path(path: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(!path.is_empty(), "gadget file path must not be empty");
    anyhow::ensure!(
        !path.contains('\0'),
        "gadget file path `{path}` must not contain NUL bytes"
    );
    anyhow::ensure!(
        !path.contains('\\'),
        "gadget file path `{path}` must use forward slashes (`/`) — backslashes are rejected regardless of host OS"
    );
    anyhow::ensure!(
        !path.starts_with('/'),
        "gadget file path `{path}` must be relative (no leading `/`)"
    );

    // Windows drive-letter detection (`C:`, `z:`, …). Rejected
    // on all platforms so a malicious gadget shipped from a
    // Windows author still fails on macOS/Linux.
    let mut bytes = path.bytes();
    if let (Some(first), Some(second)) = (bytes.next(), bytes.next())
        && first.is_ascii_alphabetic()
        && second == b':'
    {
        anyhow::bail!(
            "gadget file path `{path}` looks like a Windows absolute path — paths must be gadget-relative"
        );
    }

    // Walk the components in order, tracking the running
    // depth. A path that drops below zero at any point is
    // escaping — catches `../foo` and also the subtler
    // `a/../../bar` where the final normalized form may
    // happen to land inside the root but the walk crossed
    // the boundary.
    let mut depth: i32 = 0;
    for component in Path::new(path).components() {
        match component {
            std::path::Component::ParentDir => {
                depth -= 1;
                anyhow::ensure!(
                    depth >= 0,
                    "gadget file path `{path}` escapes the gadget root"
                );
            }
            std::path::Component::Normal(_) => depth += 1,
            std::path::Component::CurDir => {}
            std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                // Prefix covers Windows `\\?\` and drive
                // prefixes in case an exotic input slipped
                // past the earlier checks.
                anyhow::bail!(
                    "gadget file path `{path}` must be relative (no root or drive prefix)"
                );
            }
        }
    }

    Ok(normalize_path(Path::new(path)))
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
mod tests {
    use super::*;

    // =========================================================
    // GadgetSourceKind serialization
    // =========================================================

    /// Every variant must round-trip through JSON unchanged.
    /// The IPC boundary with the frontend uses JSON, so any
    /// serializer/deserializer asymmetry would surface as a
    /// silently-lost source kind on the UI.
    #[test]
    fn gadget_source_kind_round_trips_through_json() {
        for kind in [
            GadgetSourceKind::Builtin,
            GadgetSourceKind::System,
            GadgetSourceKind::User,
            GadgetSourceKind::Dev,
        ] {
            let encoded = serde_json::to_string(&kind).expect("serialize");
            let decoded: GadgetSourceKind = serde_json::from_str(&encoded).expect("deserialize");
            assert_eq!(decoded, kind, "round-trip lost information for {kind:?}");
        }
    }

    /// The wire format must stay lowercase. The TypeScript
    /// `GadgetSourceKind` string literal type depends on these
    /// exact values — if Rust ever produces `"Builtin"` or
    /// `"BUILTIN"` instead of `"builtin"`, the frontend will
    /// silently fail to match.
    #[test]
    fn gadget_source_kind_uses_lowercase_wire_names() {
        let cases = [
            (GadgetSourceKind::Builtin, "\"builtin\""),
            (GadgetSourceKind::System, "\"system\""),
            (GadgetSourceKind::User, "\"user\""),
            (GadgetSourceKind::Dev, "\"dev\""),
        ];
        for (kind, expected) in cases {
            let encoded = serde_json::to_string(&kind).expect("serialize");
            assert_eq!(encoded, expected);
        }
    }

    /// Deserialization of any other casing must fail — we
    /// rely on this strictness so typos in a consumer are
    /// caught rather than silently producing a wrong kind.
    #[test]
    fn gadget_source_kind_rejects_non_lowercase_input() {
        for bad in ["\"Builtin\"", "\"SYSTEM\"", "\"User \"", "\"\"", "null"] {
            let decoded: Result<GadgetSourceKind, _> = serde_json::from_str(bad);
            assert!(
                decoded.is_err(),
                "expected rejection for input {bad}, got {decoded:?}"
            );
        }
    }

    // =========================================================
    // validate_gadget_path: the accept-cases
    //
    // Every path a legitimate gadget author might write must
    // pass. Failing any of these would break the real-world
    // gadgets (calculator, clipboard, hello-world, template)
    // when they reference their own files.
    // =========================================================

    #[test]
    fn path_guard_accepts_bare_filename() {
        assert!(validate_gadget_path("manifest.toml").is_ok());
        assert!(validate_gadget_path("icon.webp").is_ok());
    }

    #[test]
    fn path_guard_accepts_nested_file() {
        assert!(validate_gadget_path("frontend/dist/launcher.js").is_ok());
        assert!(validate_gadget_path("migrations/001_init.sql").is_ok());
    }

    #[test]
    fn path_guard_accepts_deeply_nested_path() {
        assert!(validate_gadget_path("a/b/c/d/e/deeply_nested.bin").is_ok());
    }

    #[test]
    fn path_guard_accepts_dots_within_components() {
        // A filename that contains dots but is not a `..`
        // segment must pass — `.env.local`, `foo.bar.baz`,
        // etc. are legitimate filenames.
        assert!(validate_gadget_path("foo.bar.baz.wasm").is_ok());
        assert!(validate_gadget_path("frontend/.prettierrc.json").is_ok());
    }

    #[test]
    fn path_guard_accepts_roundtrip_into_self() {
        // `a/./b` normalizes to `a/b` — curdir segments are
        // valid even though they're unusual.
        assert!(validate_gadget_path("frontend/./launcher.js").is_ok());
    }

    #[test]
    fn path_guard_returns_normalized_output() {
        // The normalized form strips `./` and dedupes
        // separators. Callers use this for zip `by_name`
        // lookups so it must match what a well-behaved
        // manifest author would have written.
        let normalized = validate_gadget_path("frontend/./dist/launcher.js").unwrap();
        assert_eq!(normalized, Path::new("frontend/dist/launcher.js"));
    }

    // =========================================================
    // validate_gadget_path: the reject-cases
    //
    // Every form of attacker-controlled path that could
    // escape the gadget root must be rejected. Failures here
    // are the exact scenarios documented in the Gadget Path
    // Guard comment above.
    // =========================================================

    #[test]
    fn path_guard_rejects_empty_string() {
        assert!(validate_gadget_path("").is_err());
    }

    #[test]
    fn path_guard_rejects_nul_byte() {
        assert!(validate_gadget_path("foo\0bar").is_err());
        assert!(validate_gadget_path("\0").is_err());
    }

    #[test]
    fn path_guard_rejects_backslash_separator() {
        // Even on Windows we reject backslashes: gadget
        // paths are forward-slash by policy, matching the
        // zip spec. This keeps cross-platform behaviour
        // uniform.
        assert!(validate_gadget_path("frontend\\launcher.js").is_err());
        assert!(validate_gadget_path("..\\escape").is_err());
    }

    #[test]
    fn path_guard_rejects_leading_slash() {
        assert!(validate_gadget_path("/etc/passwd").is_err());
        assert!(validate_gadget_path("/").is_err());
    }

    #[test]
    fn path_guard_rejects_windows_drive_letter() {
        assert!(validate_gadget_path("C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_gadget_path("z:foo").is_err());
    }

    #[test]
    fn path_guard_rejects_parent_at_start() {
        assert!(validate_gadget_path("../secret").is_err());
        assert!(validate_gadget_path("..").is_err());
    }

    #[test]
    fn path_guard_rejects_parent_in_middle() {
        // The walking check catches paths where the running
        // depth dips below zero, even if the end result
        // happens to land back inside the root.
        assert!(validate_gadget_path("a/../../outside").is_err());
    }

    #[test]
    fn path_guard_rejects_nested_parent_traversal() {
        assert!(validate_gadget_path("../../../../etc/shadow").is_err());
        assert!(validate_gadget_path("frontend/../../escape").is_err());
    }

    /// Regression guard for the "crosses zero then returns"
    /// case: `a/../../b/c/d` normalizes to `b/c/d` which
    /// lands inside the root, but the walk visits depth -1
    /// in the middle — an attacker could otherwise abuse
    /// this to probe the filesystem structure outside the
    /// gadget.
    #[test]
    fn path_guard_rejects_depth_dip_even_if_final_inside_root() {
        assert!(validate_gadget_path("a/../../b/c").is_err());
    }

    /// Helper: create a temporary gadget directory with a
    /// manifest and optional extra files.
    fn make_gadget_dir(
        manifest_toml: &str,
        files: &[(&str, &[u8])],
    ) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("create temp dir");
        let root = dir.path().to_path_buf();

        std::fs::write(root.join("manifest.toml"), manifest_toml).expect("write manifest");

        for (path, contents) in files {
            let full = root.join(path);
            if let Some(parent) = full.parent() {
                std::fs::create_dir_all(parent).expect("create parent dirs");
            }
            std::fs::write(&full, contents).expect("write file");
        }

        (dir, root)
    }

    const MINIMAL_MANIFEST: &str = r#"
        [gadget]
        id = "test-gadget"
        name = "Test Gadget"
        description = "A test gadget"
        version = "0.1.0"
        wasm = "gadget.wasm"
        icon = "heroicons:beaker"
    "#;

    #[test]
    fn open_valid_directory() {
        let (_dir, root) =
            make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"fake wasm bytes")]);

        let source = DirectorySource::open(&root).expect("should open");
        assert_eq!(source.manifest().gadget.id.as_str(), "test-gadget");
        assert_eq!(source.root_path(), root);
    }

    // The manifest read gets the same symlink-target guard as every
    // other read: a `manifest.toml` that links out of the gadget root
    // would make the host load an outside file as the gadget's
    // manifest.
    #[cfg(unix)]
    #[test]
    fn reject_manifest_symlinked_out_of_root() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let root = dir.path().join("gadget");
        let outside = dir.path().join("outside.toml");
        std::fs::create_dir(&root).expect("create gadget dir");
        std::fs::write(&outside, MINIMAL_MANIFEST).expect("write outside manifest");
        std::os::unix::fs::symlink(&outside, root.join("manifest.toml")).expect("symlink");

        let err = DirectorySource::open(&root)
            .err()
            .expect("manifest escapes the root");
        assert!(
            format!("{err:#}").contains("escapes the gadget directory"),
            "{err:#}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn open_manifest_symlinked_inside_root() {
        let (_dir, root) =
            make_gadget_dir("", &[("real/manifest.toml", MINIMAL_MANIFEST.as_bytes())]);
        std::fs::remove_file(root.join("manifest.toml")).expect("remove placeholder");
        std::os::unix::fs::symlink(root.join("real/manifest.toml"), root.join("manifest.toml"))
            .expect("symlink");

        let source = DirectorySource::open(&root).expect("should open");
        assert_eq!(source.manifest().gadget.id.as_str(), "test-gadget");
    }

    // The root itself may be a link, such as a dev gadget linked into
    // the gadgets directory.
    #[cfg(unix)]
    #[test]
    fn open_root_that_is_a_symlink() {
        let (dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let link = dir.path().with_extension("link");
        std::os::unix::fs::symlink(&root, &link).expect("symlink");

        let source = DirectorySource::open(&link).expect("should open");
        assert_eq!(source.manifest().gadget.id.as_str(), "test-gadget");
        std::fs::remove_file(&link).expect("remove link");
    }

    #[test]
    fn open_reports_missing_manifest() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let err = DirectorySource::open(dir.path())
            .err()
            .expect("no manifest");
        assert!(format!("{err:#}").contains("manifest.toml"), "{err:#}");
    }

    #[test]
    fn read_wasm_binary() {
        let wasm_bytes = b"\x00asm fake component";
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", wasm_bytes)]);

        let source = DirectorySource::open(&root).expect("should open");
        let bytes = source.read_wasm().expect("should read wasm");
        assert_eq!(bytes, wasm_bytes);
    }

    #[test]
    fn read_nested_file() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("frontend/launcher.js", b"export function View() {}"),
            ],
        );

        let source = DirectorySource::open(&root).expect("should open");
        let js = source
            .read_file("frontend/launcher.js")
            .expect("should read");
        assert_eq!(js, b"export function View() {}");
    }

    #[test]
    fn reject_path_traversal() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = DirectorySource::open(&root).expect("should open");
        let result = source.read_file("../../../etc/passwd");
        assert!(result.is_err(), "should reject path traversal");
        assert!(
            result.unwrap_err().to_string().contains("escapes"),
            "error should mention escaping"
        );
    }

    #[test]
    fn reject_missing_manifest() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let result = DirectorySource::open(dir.path());
        assert!(result.is_err(), "should fail without manifest");
    }

    #[test]
    fn reject_invalid_manifest() {
        let (_dir, root) = make_gadget_dir("not valid toml [[[", &[]);

        let result = DirectorySource::open(&root);
        assert!(result.is_err(), "should fail with invalid toml");
    }

    #[test]
    fn reject_nonexistent_file() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = DirectorySource::open(&root).expect("should open");
        let err = source
            .read_file("does-not-exist.txt")
            .expect_err("should fail for missing file");
        // The error must describe the missing-file condition,
        // NOT claim the path escapes the gadget directory.
        // On macOS, `canonicalize()` on a tempdir path yields
        // `/private/var/...` while lexical joins yield
        // `/var/...`; an incorrect starts_with check against
        // the canonical root in the missing-file branch would
        // surface the wrong error here.
        let msg = format!("{err:#}");
        assert!(
            !msg.contains("escapes"),
            "missing file must not surface as traversal error (got: {msg})"
        );
        assert!(
            msg.contains("does-not-exist.txt"),
            "error should name the missing file (got: {msg})"
        );
    }

    // A link whose target is missing is "not found". The read must not
    // go through the link a second time, where a target created in
    // between would be read from outside the root.
    #[cfg(unix)]
    #[test]
    fn dangling_symlink_reads_as_not_found() {
        let (dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let target = dir.path().with_extension("later");
        std::os::unix::fs::symlink(&target, root.join("data.json")).expect("symlink");

        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .read_file("data.json")
            .expect_err("target is missing");
        let msg = format!("{err:#}");
        assert!(msg.contains("data.json"), "{msg}");
        assert!(!msg.contains("escapes"), "{msg}");
        let io = err.downcast_ref::<std::io::Error>().expect("io error");
        assert_eq!(io.kind(), std::io::ErrorKind::NotFound);
        assert!(!source.file_exists("data.json").expect("probe"));
    }

    // A missing file below a directory link that leaves the root is
    // outside the root, not merely absent.
    #[cfg(unix)]
    #[test]
    fn missing_file_below_escaping_dir_link_escapes() {
        let outside = tempfile::tempdir().expect("outside dir");
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        std::os::unix::fs::symlink(outside.path(), root.join("assets")).expect("symlink");

        let source = DirectorySource::open(&root).expect("open");
        let err = source.read_file("assets/missing.png").expect_err("escapes");
        assert!(format!("{err:#}").contains("escapes"), "{err:#}");
        let err = source
            .file_exists("assets/missing.png")
            .expect_err("escapes");
        assert!(format!("{err:#}").contains("escapes"), "{err:#}");
    }

    #[test]
    fn read_wasm_fails_if_wasm_file_missing() {
        // Manifest references gadget.wasm but we don't create it.
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[]);

        let source = DirectorySource::open(&root).expect("should open");
        let result = source.read_wasm();
        assert!(result.is_err(), "should fail when wasm file is missing");
    }

    #[test]
    fn read_file_with_dot_segments() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("frontend/launcher.js", b"js content"),
            ],
        );

        let source = DirectorySource::open(&root).expect("should open");

        // "frontend/../frontend/launcher.js" should resolve
        // to "frontend/launcher.js" and succeed.
        let result = source.read_file("frontend/../frontend/launcher.js");
        assert!(result.is_ok(), "dot segments within bounds should work");
        assert_eq!(result.unwrap(), b"js content");
    }

    #[test]
    fn reject_traversal_via_dot_segments_to_sibling() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = DirectorySource::open(&root).expect("should open");

        // Try to escape via "frontend/../../other-dir/secret"
        let result = source.read_file("frontend/../../other-dir/secret");
        assert!(result.is_err(), "should reject escape via dot segments");
    }

    #[test]
    fn read_deeply_nested_file() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("a/b/c/d/deep.txt", b"deep content"),
            ],
        );

        let source = DirectorySource::open(&root).expect("should open");
        let content = source.read_file("a/b/c/d/deep.txt").expect("should read");
        assert_eq!(content, b"deep content");
    }

    #[test]
    fn read_binary_file_preserves_bytes() {
        // Ensure we handle non-UTF-8 binary data correctly.
        let binary: Vec<u8> = (0..=255).collect();
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("data.bin", &binary)],
        );

        let source = DirectorySource::open(&root).expect("should open");
        let content = source.read_file("data.bin").expect("should read");
        assert_eq!(content, binary);
    }

    #[test]
    fn manifest_accessible_after_open() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = DirectorySource::open(&root).expect("should open");

        // Verify the full manifest is accessible through the trait.
        let manifest = source.manifest();
        assert_eq!(manifest.gadget.id.as_str(), "test-gadget");
        assert_eq!(manifest.gadget.name, "Test Gadget");
        assert_eq!(manifest.gadget.description, "A test gadget");
        assert_eq!(manifest.gadget.version, "0.1.0");
        assert_eq!(manifest.gadget.wasm, "gadget.wasm");
    }

    #[test]
    fn open_nonexistent_directory() {
        let result = DirectorySource::open("/nonexistent/path/to/gadget");
        assert!(result.is_err(), "should fail for nonexistent directory");
    }

    // =====================================================
    // normalize_path unit tests
    // =====================================================

    #[test]
    fn normalize_resolves_parent_dir() {
        let input = Path::new("/a/b/../c");
        let normalized = normalize_path(input);
        assert_eq!(normalized, PathBuf::from("/a/c"));
    }

    #[test]
    fn normalize_resolves_current_dir() {
        let input = Path::new("/a/./b/./c");
        let normalized = normalize_path(input);
        assert_eq!(normalized, PathBuf::from("/a/b/c"));
    }

    #[test]
    fn normalize_handles_excessive_parent_dirs() {
        // Going above root should just stop at root.
        let input = Path::new("/a/../../../b");
        let normalized = normalize_path(input);
        assert_eq!(normalized, PathBuf::from("/b"));
    }

    #[test]
    fn normalize_preserves_absolute_path() {
        let input = Path::new("/a/b/c");
        let normalized = normalize_path(input);
        assert_eq!(normalized, PathBuf::from("/a/b/c"));
    }

    // =====================================================
    // ArchiveSource tests
    //
    // Each test builds an in-memory zip archive via
    // ZipWriter, writes it to a temp file, then opens it
    // with ArchiveSource.
    // =====================================================

    use crate::wasm::manifest::test_helpers::{
        write_archive, write_archive_declaring, write_archive_without_manifest,
    };

    // Each failing step of opening a gadget names itself as an
    // imperative context above the cause; logs and copied details show
    // the chain.
    #[test]
    fn opening_a_missing_directory_names_the_manifest_read() {
        let Err(error) = DirectorySource::open("/nonexistent/gadget") else {
            panic!("no such directory")
        };
        assert!(
            format!("{error:#}")
                .starts_with("read the manifest at /nonexistent/gadget/manifest.toml: "),
            "{error:#}"
        );
    }

    #[test]
    fn opening_a_directory_with_a_broken_manifest_names_the_parse() {
        let (_dir, root) = make_gadget_dir("not = [toml", &[]);
        let Err(error) = DirectorySource::open(&root) else {
            panic!("the manifest is broken")
        };
        let text = format!("{error:#}");
        assert!(text.starts_with("parse the manifest at "), "{text}");
    }

    #[test]
    fn opening_a_missing_archive_names_the_open() {
        let Err(error) = ArchiveSource::open("/nonexistent/gadget.torchsnap") else {
            panic!("no archive")
        };
        assert!(
            format!("{error:#}").starts_with("open the archive at /nonexistent/gadget.torchsnap: "),
            "{error:#}"
        );
    }

    #[test]
    fn opening_a_file_that_is_no_zip_names_the_zip_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("plain.torchsnap");
        std::fs::write(&path, b"not a zip").expect("write");
        let Err(error) = ArchiveSource::open(&path) else {
            panic!("not a zip")
        };
        let text = format!("{error:#}");
        assert!(text.starts_with("read the zip archive at "), "{text}");
    }

    #[test]
    fn a_file_missing_from_an_archive_names_the_read() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("opens");
        let error = source.read_file("absent.txt").expect_err("absent");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("read the gadget file `absent.txt` from the archive: "),
            "{text}"
        );
    }

    #[test]
    fn a_directory_file_that_is_missing_names_the_read() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("opens");
        let error = source.read_file("absent.txt").expect_err("absent");
        let text = format!("{error:#}");
        assert!(
            text.starts_with("read the gadget file `absent.txt`: "),
            "{text}"
        );
    }

    #[test]
    fn archive_open_valid() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"fake wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        assert_eq!(source.manifest().gadget.id.as_str(), "test-gadget");
    }

    #[test]
    fn archive_read_wasm() {
        let wasm_bytes = b"\x00asm fake component";
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", wasm_bytes)]);

        let source = ArchiveSource::open(&path).expect("should open");
        let bytes = source.read_wasm().expect("should read wasm");
        assert_eq!(bytes, wasm_bytes);
    }

    #[test]
    fn archive_read_nested_file() {
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("frontend/launcher.js", b"export function View() {}"),
            ],
        );

        let source = ArchiveSource::open(&path).expect("should open");
        let js = source
            .read_file("frontend/launcher.js")
            .expect("should read");
        assert_eq!(js, b"export function View() {}");
    }

    #[test]
    fn archive_read_binary_preserves_bytes() {
        let binary: Vec<u8> = (0..=255).collect();
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("data.bin", &binary)],
        );

        let source = ArchiveSource::open(&path).expect("should open");
        let content = source.read_file("data.bin").expect("should read");
        assert_eq!(content, binary);
    }

    #[test]
    fn archive_manifest_accessible() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        let manifest = source.manifest();
        assert_eq!(manifest.gadget.id.as_str(), "test-gadget");
        assert_eq!(manifest.gadget.name, "Test Gadget");
        assert_eq!(manifest.gadget.description, "A test gadget");
        assert_eq!(manifest.gadget.version, "0.1.0");
        assert_eq!(manifest.gadget.wasm, "gadget.wasm");
    }

    #[test]
    fn archive_reject_missing_manifest() {
        let (_dir, path) = write_archive_without_manifest(&[("gadget.wasm", b"wasm")]);

        let result = ArchiveSource::open(&path);
        assert!(result.is_err(), "should fail without manifest.toml");
    }

    #[test]
    fn archive_reject_invalid_manifest() {
        let (_dir, path) = write_archive("not valid toml [[[", &[]);

        let result = ArchiveSource::open(&path);
        assert!(result.is_err(), "should fail with invalid toml");
    }

    #[test]
    fn archive_reject_nonexistent_file() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        let result = source.read_file("does-not-exist.txt");
        assert!(result.is_err(), "should fail for missing file");
    }

    #[test]
    fn archive_reject_path_traversal() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        let result = source.read_file("../../../etc/passwd");
        assert!(result.is_err(), "should reject path traversal");
        assert!(
            result.unwrap_err().to_string().contains("escapes"),
            "error should mention escaping"
        );
    }

    #[test]
    fn archive_reject_dot_segment_escape() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        let result = source.read_file("frontend/../../secret");
        assert!(result.is_err(), "should reject escape via dot segments");
    }

    #[test]
    fn archive_reject_absolute_path() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);

        let source = ArchiveSource::open(&path).expect("should open");
        let result = source.read_file("/etc/passwd");
        assert!(result.is_err(), "should reject absolute path");
        assert!(
            result.unwrap_err().to_string().contains("relative"),
            "error should mention relative"
        );
    }

    #[test]
    fn archive_read_wasm_missing() {
        // Manifest references gadget.wasm but archive doesn't contain it.
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[]);

        let source = ArchiveSource::open(&path).expect("should open");
        let result = source.read_wasm();
        assert!(result.is_err(), "should fail when wasm file is missing");
    }

    #[test]
    fn archive_not_a_zip() {
        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("not-a-zip.torchsnap");
        std::fs::write(&path, b"this is not a zip file").expect("write");

        let result = ArchiveSource::open(&path);
        assert!(result.is_err(), "should fail for non-zip file");
    }

    #[test]
    fn archive_empty_zip() {
        use std::io::Cursor;
        use zip::ZipWriter;

        // Create a valid but empty zip (no entries at all).
        let mut buf = Cursor::new(Vec::new());
        {
            let writer = ZipWriter::new(&mut buf);
            writer.finish().expect("finalize empty zip");
        }

        let dir = tempfile::tempdir().expect("create temp dir");
        let path = dir.path().join("empty.torchsnap");
        std::fs::write(&path, buf.into_inner()).expect("write");

        let result = ArchiveSource::open(&path);
        assert!(result.is_err(), "should fail for empty zip (no manifest)");
    }

    #[test]
    fn archive_nonexistent_path() {
        let result = ArchiveSource::open("/nonexistent/path/to/gadget.torchsnap");
        assert!(result.is_err(), "should fail for nonexistent archive");
    }

    // =====================================================
    // file_exists — DirectorySource
    //
    // Coverage target: the full happy / missing matrix plus
    // every rejection category `validate_gadget_path` can
    // surface. `file_exists` must share the same lexical
    // guard as `read_file`; the tests assert behavioral
    // parity for the guard paths so a future divergence
    // (e.g. someone forgetting to call the guard) breaks
    // here first.
    // =====================================================

    #[test]
    fn file_exists_returns_true_for_existing_directory_file() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("data/bangs.json", b"[]")],
        );
        let source = DirectorySource::open(&root).expect("open");
        assert!(
            source
                .file_exists("data/bangs.json")
                .expect("probe succeeds")
        );
    }

    #[test]
    fn file_exists_returns_false_for_missing_directory_file() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        assert!(
            !source
                .file_exists("not-here.json")
                .expect("probe succeeds even for missing")
        );
    }

    #[test]
    fn file_exists_returns_false_for_directory_entry() {
        // `file_exists` reports true only for regular files.
        // A subdirectory returns `Ok(false)` so callers
        // don't treat it as a readable asset.
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("assets/thing.txt", b"hi")],
        );
        let source = DirectorySource::open(&root).expect("open");
        assert!(
            !source
                .file_exists("assets")
                .expect("probe succeeds for dir"),
            "directory entries are not files"
        );
    }

    #[test]
    fn file_exists_rejects_traversal_path() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .file_exists("../../../etc/passwd")
            .expect_err("traversal must error");
        assert!(
            err.to_string().contains("escapes"),
            "error should match read_file's traversal message (got: {err})"
        );
    }

    #[test]
    fn file_exists_rejects_absolute_path() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .file_exists("/etc/passwd")
            .expect_err("absolute must error");
        assert!(
            err.to_string().contains("relative"),
            "error should mention relative (got: {err})"
        );
    }

    #[test]
    fn file_exists_rejects_backslash_path() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .file_exists("frontend\\launcher.js")
            .expect_err("backslash must error");
        assert!(
            err.to_string().contains("backslash"),
            "error should mention backslash (got: {err})"
        );
    }

    #[test]
    fn file_exists_rejects_empty_path() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source.file_exists("").expect_err("empty must error");
        assert!(
            err.to_string().contains("empty"),
            "error should mention empty (got: {err})"
        );
    }

    #[test]
    fn file_exists_rejects_nul_byte_path() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .file_exists("data\0hidden")
            .expect_err("NUL must error");
        assert!(
            err.to_string().contains("NUL"),
            "error should mention NUL (got: {err})"
        );
    }

    #[test]
    fn file_exists_rejects_windows_drive_letter() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = DirectorySource::open(&root).expect("open");
        let err = source
            .file_exists("C:/Windows/System32/config/SAM")
            .expect_err("drive letter must error");
        let msg = err.to_string();
        // The guard rejects via either the Windows-drive
        // branch or the backslash-rule depending on the
        // normalizer; both paths count as a rejection.
        assert!(
            msg.contains("Windows") || msg.contains("relative") || msg.contains("backslash"),
            "error should identify the path as absolute/windows (got: {msg})"
        );
    }

    #[test]
    fn file_exists_handles_dot_segments_within_bounds() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("frontend/launcher.js", b"js content"),
            ],
        );
        let source = DirectorySource::open(&root).expect("open");
        assert!(
            source
                .file_exists("frontend/../frontend/launcher.js")
                .expect("dot segments in bounds are fine")
        );
    }

    #[test]
    fn file_exists_returns_false_after_file_removed() {
        let (dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("transient.txt", b"will go")],
        );
        let source = DirectorySource::open(&root).expect("open");
        assert!(source.file_exists("transient.txt").expect("present"));
        std::fs::remove_file(dir.path().join("transient.txt")).expect("rm");
        assert!(
            !source
                .file_exists("transient.txt")
                .expect("absent is not an error"),
            "file should be gone after removal"
        );
    }

    #[test]
    fn file_exists_returns_true_for_deeply_nested_file() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("a/b/c/d/deep.txt", b"deep content"),
            ],
        );
        let source = DirectorySource::open(&root).expect("open");
        assert!(
            source
                .file_exists("a/b/c/d/deep.txt")
                .expect("deep probe ok")
        );
    }

    // =====================================================
    // file_exists — ArchiveSource
    //
    // The zip crate surfaces a missing entry as
    // `ZipError::FileNotFound`. The `archive_file_exists_*`
    // tests lock in that branch so a future zip crate
    // upgrade that renames the variant (or the
    // implementation that stops matching on it) trips here
    // before gadgets regress.
    // =====================================================

    #[test]
    fn archive_file_exists_returns_true_for_existing_entry() {
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("data/bangs.json", b"[]")],
        );
        let source = ArchiveSource::open(&path).expect("open");
        assert!(source.file_exists("data/bangs.json").expect("probe ok"));
    }

    #[test]
    fn archive_file_exists_returns_false_for_missing_entry() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");
        assert!(
            !source
                .file_exists("not-in-archive.txt")
                .expect("missing entry is Ok(false), not Err")
        );
    }

    #[test]
    fn archive_file_exists_rejects_traversal_path() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");
        let err = source
            .file_exists("../../../etc/passwd")
            .expect_err("traversal must error");
        assert!(
            err.to_string().contains("escapes"),
            "error should mention escaping (got: {err})"
        );
    }

    #[test]
    fn archive_file_exists_rejects_absolute_path() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");
        let err = source
            .file_exists("/etc/passwd")
            .expect_err("absolute must error");
        assert!(
            err.to_string().contains("relative"),
            "error should mention relative (got: {err})"
        );
    }

    #[test]
    fn archive_file_exists_rejects_backslash_path() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");
        let err = source
            .file_exists("frontend\\launcher.js")
            .expect_err("backslash must error");
        assert!(
            err.to_string().contains("backslash"),
            "error should mention backslash (got: {err})"
        );
    }

    #[test]
    fn archive_file_exists_rejects_empty_path() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");
        let err = source.file_exists("").expect_err("empty must error");
        assert!(
            err.to_string().contains("empty"),
            "error should mention empty (got: {err})"
        );
    }

    #[test]
    fn archive_file_exists_handles_nested_entry() {
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("a/b/c/d/deep.txt", b"deep")],
        );
        let source = ArchiveSource::open(&path).expect("open");
        assert!(source.file_exists("a/b/c/d/deep.txt").expect("probe ok"));
        assert!(
            !source
                .file_exists("a/b/c/d/not-there.txt")
                .expect("missing nested is Ok(false)")
        );
    }

    #[test]
    fn archive_file_exists_survives_multiple_probes() {
        // Regression guard: probing the archive must not
        // consume or corrupt the shared mutex-protected
        // reader. Run several reads / probes in sequence
        // and verify both shapes of call continue to work.
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("a.txt", b"a"), ("b.txt", b"b")],
        );
        let source = ArchiveSource::open(&path).expect("open");
        assert!(source.file_exists("a.txt").expect("a"));
        assert_eq!(source.read_file("a.txt").expect("read a"), b"a");
        assert!(source.file_exists("b.txt").expect("b"));
        assert!(!source.file_exists("c.txt").expect("c missing"));
        assert_eq!(source.read_file("b.txt").expect("read b"), b"b");
    }

    // =====================================================
    // Size limits
    //
    // An archive entry declares its own uncompressed size, and a
    // deflate stream of a few kilobytes expands to megabytes, so
    // these tests build entries of zeros, which deflate to about a
    // thousandth of their size.
    // =====================================================

    /// An entry that declares gigabytes and holds ten bytes must not leave a
    /// buffer sized by the claim behind: the capacity stays with the caller
    /// for as long as it keeps the bytes.
    #[test]
    fn a_lying_entry_keeps_no_buffer_sized_by_its_claim() {
        let mut ten_bytes: &[u8] = b"0123456789";

        let bytes = read_capped(&mut ten_bytes, "lie.bin", MAX_ASSET_BYTES, u64::MAX, "read")
            .expect("ten bytes are within the cap");

        assert_eq!(bytes, b"0123456789");
        assert!(bytes.capacity() <= 1 << 20, "{} bytes", bytes.capacity());
    }

    #[test]
    fn the_initial_capacity_never_trusts_a_declared_size_past_the_cap() {
        assert_eq!(initial_capacity(5, 100), 5);
        assert_eq!(initial_capacity(100, 100), 100);
        // One byte of room for the sentinel, so reading small files never grows the buffer.
        assert_eq!(initial_capacity(101, 100), 101);
        assert_eq!(initial_capacity(102, 100), 101);
        assert_eq!(initial_capacity(u64::MAX, 100), 101);
        // A large honest or lying claim is reserved only up to the bound.
        let bound = MAX_INITIAL_RESERVATION_BYTES as usize;
        assert_eq!(initial_capacity(1 << 62, MAX_ASSET_BYTES), bound);
        assert_eq!(initial_capacity(2 * bound as u64, MAX_ASSET_BYTES), bound);
        assert_eq!(
            initial_capacity(bound as u64 - 1, MAX_ASSET_BYTES),
            bound - 1
        );
        // A cap of `u64::MAX` must not overflow the sentinel byte.
        assert_eq!(initial_capacity(7, u64::MAX), 7);
    }

    #[test]
    fn a_directory_file_of_exactly_the_cap_reads_and_one_byte_more_is_refused() {
        let (_dir, root) = make_gadget_dir(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("ten.bin", &[7; 10]),
                ("eleven.bin", &[7; 11]),
            ],
        );
        let source = DirectorySource::open(&root).expect("open");

        assert_eq!(
            source.read_file_capped("ten.bin", 10).expect("at the cap"),
            vec![7; 10]
        );
        let error = source
            .read_file_capped("eleven.bin", 10)
            .expect_err("one byte over the cap");
        assert_eq!(
            format!("{error:#}"),
            "gadget file `eleven.bin` exceeds the 10-byte decompressed size limit"
        );
        assert!(source.read_file_capped("missing.bin", 10).is_err());
    }

    #[test]
    fn an_archive_file_of_exactly_the_cap_reads_and_one_byte_more_is_refused() {
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("ten.bin", &[7; 10]),
                ("eleven.bin", &[7; 11]),
            ],
        );
        let source = ArchiveSource::open(&path).expect("open");

        assert_eq!(
            source.read_file_capped("ten.bin", 10).expect("at the cap"),
            vec![7; 10]
        );
        let error = source
            .read_file_capped("eleven.bin", 10)
            .expect_err("one byte over the cap");
        assert_eq!(
            format!("{error:#}"),
            "gadget file `eleven.bin` exceeds the 10-byte decompressed size limit"
        );
    }

    #[test]
    fn an_archive_file_that_expands_past_the_asset_cap_is_refused() {
        let at_cap = vec![0u8; MAX_ASSET_BYTES as usize];
        let over_cap = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[
                ("gadget.wasm", b"wasm"),
                ("at.bin", &at_cap),
                ("over.bin", &over_cap),
            ],
        );
        let source = ArchiveSource::open(&path).expect("open");

        assert_eq!(
            source.read_file("at.bin").expect("at the cap").len(),
            at_cap.len()
        );
        let error = source.read_file("over.bin").expect_err("a zip bomb");
        assert_eq!(
            format!("{error:#}"),
            format!(
                "gadget file `over.bin` exceeds the {MAX_ASSET_BYTES}-byte decompressed size limit"
            )
        );
    }

    fn declared_entries_error(path: &std::path::Path) -> String {
        let source = ArchiveSource::open(path).expect("open");
        format!(
            "{:#}",
            source
                .check_entries_within_caps()
                .expect_err("an entry over its cap")
        )
    }

    #[test]
    fn an_asset_that_expands_past_the_asset_cap_is_refused_by_name_at_install() {
        let over_cap = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("over.bin", &over_cap)],
        );

        assert_eq!(
            declared_entries_error(&path),
            format!(
                "gadget file `over.bin` exceeds the {MAX_ASSET_BYTES}-byte decompressed size limit"
            )
        );
    }

    #[test]
    fn an_asset_at_the_asset_cap_passes_the_install_check() {
        let at_cap = vec![0u8; MAX_ASSET_BYTES as usize];
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("gadget.wasm", b"wasm"), ("at.bin", &at_cap)],
        );
        let source = ArchiveSource::open(&path).expect("open");

        source
            .check_entries_within_caps()
            .expect("an asset at the cap is fine");
    }

    #[test]
    fn a_header_that_declares_more_than_the_cap_is_refused_at_install() {
        let (_dir, path) =
            write_archive_declaring(MINIMAL_MANIFEST, "big.bin", b"0123456789", u64::MAX);

        assert_eq!(
            declared_entries_error(&path),
            format!(
                "gadget file `big.bin` exceeds the {MAX_ASSET_BYTES}-byte decompressed size limit"
            )
        );
    }

    #[test]
    fn a_component_between_the_asset_cap_and_the_wasm_cap_passes_the_install_check() {
        let wasm = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", &wasm)]);
        let source = ArchiveSource::open(&path).expect("open");

        source
            .check_entries_within_caps()
            .expect("the component has the larger cap");
    }

    #[test]
    fn a_component_named_through_a_dot_segment_keeps_the_wasm_cap() {
        let manifest = MINIMAL_MANIFEST.replace("\"gadget.wasm\"", "\"./gadget.wasm\"");
        let wasm = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        let (_dir, path) = write_archive(&manifest, &[("gadget.wasm", &wasm)]);
        let source = ArchiveSource::open(&path).expect("open");

        source
            .check_entries_within_caps()
            .expect("the manifest's spelling does not change the cap");
    }

    #[test]
    fn a_component_declaring_more_than_the_wasm_cap_is_refused_at_install() {
        let manifest_wasm = "gadget.wasm";
        let (_dir, path) = write_archive_declaring(
            MINIMAL_MANIFEST,
            manifest_wasm,
            b"0123456789",
            MAX_WASM_BYTES + 1,
        );

        assert_eq!(
            declared_entries_error(&path),
            format!(
                "gadget file `gadget.wasm` exceeds the {MAX_WASM_BYTES}-byte decompressed size limit"
            )
        );
    }

    #[test]
    fn a_directory_entry_is_ignored_by_the_install_check() {
        use std::io::Write as _;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default();
            writer.start_file("manifest.toml", options).expect("start");
            writer
                .write_all(MINIMAL_MANIFEST.as_bytes())
                .expect("write");
            writer.add_directory("assets/", options).expect("directory");
            writer.start_file("gadget.wasm", options).expect("start");
            writer.write_all(b"wasm").expect("write");
            writer.finish().expect("finish");
        }
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("gadget.torchsnap");
        std::fs::write(&path, buf.into_inner()).expect("write archive");
        let source = ArchiveSource::open(&path).expect("open");

        source
            .check_entries_within_caps()
            .expect("a directory has no size");
    }

    #[test]
    fn a_wasm_component_may_be_larger_than_an_asset() {
        let wasm = vec![0u8; MAX_ASSET_BYTES as usize + 1];
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", &wasm)]);
        let source = ArchiveSource::open(&path).expect("open");

        assert!(
            source.read_file("gadget.wasm").is_err(),
            "an asset of that size is refused"
        );
        assert_eq!(
            source.read_wasm().expect("a component of that size").len(),
            wasm.len()
        );
    }

    #[test]
    fn a_manifest_over_its_cap_is_refused_whatever_bytes_the_cut_falls_in() {
        let filler = |unit: &str| unit.repeat(MAX_MANIFEST_BYTES as usize);
        // Two-byte characters put byte `cap + 1` in the middle of one.
        for unit in ["a", "\u{e9}"] {
            let manifest = format!("{MINIMAL_MANIFEST}\n# {}\n", filler(unit));
            let (_dir, path) = write_archive(&manifest, &[("gadget.wasm", b"wasm")]);

            let Err(error) = ArchiveSource::open(&path) else {
                panic!("a manifest of {} bytes opens", manifest.len())
            };

            assert!(
                format!("{error:#}").ends_with(&format!(
                    "gadget file `manifest.toml` exceeds the {MAX_MANIFEST_BYTES}-byte decompressed size limit"
                )),
                "{error:#}"
            );
        }
    }

    #[test]
    fn a_manifest_that_is_no_utf8_text_keeps_its_own_error() {
        let (_dir, path) = write_archive_without_manifest(&[("manifest.toml", &[0xff, 0xfe])]);

        let Err(error) = ArchiveSource::open(&path) else {
            panic!("no text")
        };

        assert!(
            format!("{error:#}").starts_with("read manifest.toml from the archive"),
            "{error:#}"
        );
    }

    // `Vec::with_capacity` panics for a size above `isize::MAX` and aborts
    // the process when the allocator refuses a huge one, so a lying header
    // must never size a buffer.
    #[test]
    fn a_header_that_declares_an_absurd_size_does_not_size_the_buffer() {
        let (_dir, path) =
            write_archive_declaring(MINIMAL_MANIFEST, "big.bin", b"0123456789", u64::MAX);
        let source = ArchiveSource::open(&path).expect("the archive opens");

        let bytes = source
            .read_file_capped("big.bin", 1024)
            .expect("ten bytes are within the cap");

        assert_eq!(bytes, b"0123456789");
    }

    // =====================================================
    // Checking a component without keeping it
    // =====================================================

    #[test]
    fn a_component_of_exactly_the_cap_passes_and_one_byte_more_is_refused() {
        let (_dir, path) = write_archive(
            MINIMAL_MANIFEST,
            &[("ten.bin", &[7; 10]), ("eleven.bin", &[7; 11])],
        );
        let source = ArchiveSource::open(&path).expect("open");

        source.check_within("ten.bin", 10).expect("at the cap");
        let error = source
            .check_within("eleven.bin", 10)
            .expect_err("one byte over the cap");
        assert_eq!(
            format!("{error:#}"),
            "gadget file `eleven.bin` exceeds the 10-byte decompressed size limit"
        );
    }

    #[test]
    fn the_component_check_reads_the_wasm_entry_the_manifest_names() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        let source = ArchiveSource::open(&path).expect("open");

        source.check_wasm_within_cap().expect("a small component");
    }

    #[test]
    fn a_missing_component_fails_the_check_naming_the_read() {
        let (_dir, path) = write_archive(MINIMAL_MANIFEST, &[]);
        let source = ArchiveSource::open(&path).expect("open");

        let error = source
            .check_wasm_within_cap()
            .expect_err("no component in the archive");

        assert!(
            format!("{error:#}").starts_with("read the gadget file `gadget.wasm` from the archive"),
            "{error:#}"
        );
    }

    #[test]
    fn an_entry_that_declares_too_much_is_judged_by_its_real_bytes() {
        let (_dir, path) =
            write_archive_declaring(MINIMAL_MANIFEST, "big.bin", b"0123456789", u64::MAX);
        let source = ArchiveSource::open(&path).expect("open");

        source
            .check_within("big.bin", 10)
            .expect("ten real bytes are within the cap");
        assert!(source.check_within("big.bin", 9).is_err());
    }

    #[test]
    fn an_entry_that_declares_less_than_it_holds_fails_the_decompression() {
        let (_dir, path) = write_archive_declaring(MINIMAL_MANIFEST, "lie.bin", &[7; 64], 10);
        let source = ArchiveSource::open(&path).expect("open");

        let error = source
            .check_within("lie.bin", 1024)
            .expect_err("64 bytes under a declared size of 10");

        assert!(
            format!("{error:#}").starts_with("decompress the gadget file `lie.bin`"),
            "{error:#}"
        );
    }

    #[test]
    fn an_entry_with_a_wrong_checksum_fails_the_check() {
        use std::io::Write as _;

        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file("manifest.toml", options).expect("start");
            writer
                .write_all(MINIMAL_MANIFEST.as_bytes())
                .expect("write");
            writer.start_file("gadget.wasm", options).expect("start");
            writer.write_all(b"ABCDEFGHIJ").expect("write");
            writer.finish().expect("finish");
        }
        let mut bytes = buf.into_inner();
        // A stored entry keeps its bytes as they are, so changing one leaves
        // the checksum in both headers stale.
        let at = bytes
            .windows(10)
            .position(|window| window == b"ABCDEFGHIJ")
            .expect("the stored component is in the archive");
        bytes[at] = b'Z';
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("gadget.torchsnap");
        std::fs::write(&path, bytes).expect("write archive");
        let source = ArchiveSource::open(&path).expect("open");

        let error = source
            .check_wasm_within_cap()
            .expect_err("the checksum no longer matches");

        assert!(
            format!("{error:#}").starts_with("decompress the gadget file `gadget.wasm`"),
            "{error:#}"
        );
    }

    // =====================================================
    // Reads out of a gadget directory
    //
    // A directory in any root is as untrusted as an archive:
    // a hand-placed gadget decides how large its files are
    // and what sits at their paths. Sparse files give the
    // size without the disk space.
    // =====================================================

    fn write_sparse(path: &Path, length: u64) {
        std::fs::File::create(path)
            .expect("create sparse file")
            .set_len(length)
            .expect("extend sparse file");
    }

    /// Run `work` on its own thread and give it `seconds` to answer. A
    /// read that opens a FIFO blocks until a writer shows up, so the thread
    /// keeps a regression from hanging the whole test run.
    #[cfg(unix)]
    fn answers_within<T: Send + 'static>(
        seconds: u64,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(sender.send(work()));
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(seconds))
            .expect("the read blocked on the FIFO instead of refusing it")
    }

    #[cfg(unix)]
    fn make_fifo(path: &Path) {
        let made = std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .expect("mkfifo exists on unix");
        assert!(made.success());
    }

    #[test]
    fn a_directory_file_past_the_asset_cap_is_refused() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        write_sparse(&root.join("at.bin"), MAX_ASSET_BYTES);
        write_sparse(&root.join("over.bin"), MAX_ASSET_BYTES + 1);
        let source = DirectorySource::open(&root).expect("open");

        assert_eq!(
            source.read_file("at.bin").expect("at the cap").len() as u64,
            MAX_ASSET_BYTES
        );
        let error = source.read_file("over.bin").expect_err("past the cap");
        assert_eq!(
            format!("{error:#}"),
            format!(
                "gadget file `over.bin` exceeds the {MAX_ASSET_BYTES}-byte decompressed size limit"
            )
        );
    }

    #[test]
    fn a_directory_component_past_the_wasm_cap_is_refused() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[]);
        write_sparse(&root.join("gadget.wasm"), MAX_WASM_BYTES + 1);
        let source = DirectorySource::open(&root).expect("open");

        let error = source.read_wasm().expect_err("past the cap");

        assert_eq!(
            format!("{error:#}"),
            format!(
                "gadget file `gadget.wasm` exceeds the {MAX_WASM_BYTES}-byte decompressed size limit"
            )
        );
    }

    /// Only a read that stops at the cap returns for a file this long;
    /// one that reads it all, or sizes a buffer by it, runs out of memory.
    /// The size only costs nothing on a file system with sparse files, so
    /// the test stands down where the file takes real blocks.
    #[cfg(unix)]
    #[test]
    fn a_directory_file_of_sixteen_gibibytes_is_refused_at_the_cap() {
        use std::os::unix::fs::MetadataExt as _;

        const LENGTH: u64 = 16 << 30;
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        write_sparse(&root.join("huge.bin"), LENGTH);
        let allocated = std::fs::metadata(root.join("huge.bin"))
            .expect("metadata of the sparse file")
            .blocks()
            * 512;
        if allocated >= LENGTH / 2 {
            return;
        }
        let source = DirectorySource::open(&root).expect("open");

        let error = source
            .read_file_capped("huge.bin", 10)
            .expect_err("far past the cap");

        assert_eq!(
            format!("{error:#}"),
            "gadget file `huge.bin` exceeds the 10-byte decompressed size limit"
        );
    }

    #[test]
    fn a_directory_manifest_over_its_cap_is_refused() {
        let manifest = format!(
            "{MINIMAL_MANIFEST}\n# {}\n",
            "a".repeat(MAX_MANIFEST_BYTES as usize)
        );
        let (_dir, root) = make_gadget_dir(&manifest, &[("gadget.wasm", b"wasm")]);

        let Err(error) = DirectorySource::open(&root) else {
            panic!("a manifest of {} bytes opens", manifest.len())
        };

        assert!(
            format!("{error:#}").ends_with(&format!(
                "gadget file `manifest.toml` exceeds the {MAX_MANIFEST_BYTES}-byte decompressed size limit"
            )),
            "{error:#}"
        );
    }

    #[test]
    fn a_directory_manifest_keeps_its_read_context_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");

        let Err(error) = DirectorySource::open(dir.path()) else {
            panic!("no manifest")
        };

        assert!(
            format!("{error:#}").starts_with("read the manifest at "),
            "{error:#}"
        );
    }

    #[test]
    fn a_directory_path_is_not_a_file_to_read() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("sub/inner.txt", b"x")]);
        let source = DirectorySource::open(&root).expect("open");

        let error = source.read_file("sub").expect_err("a directory");

        assert_eq!(
            format!("{error:#}"),
            "gadget file `sub` is not a regular file"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_in_a_gadget_directory_is_refused_without_blocking() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("gadget.wasm", b"wasm")]);
        make_fifo(&root.join("pipe"));
        let source = DirectorySource::open(&root).expect("open");

        let result = answers_within(10, move || source.read_file("pipe"));

        let error = result.expect_err("a FIFO has no bytes to read");
        assert_eq!(
            format!("{error:#}"),
            "gadget file `pipe` is not a regular file"
        );
    }

    /// The canonical path a read starts from holds no symlink, so a link at
    /// its last component means the file was swapped after the path was
    /// resolved.
    #[cfg(unix)]
    #[test]
    fn a_symlink_swapped_in_after_resolution_is_not_followed() {
        let (_dir, root) = make_gadget_dir(MINIMAL_MANIFEST, &[("target.txt", b"inside")]);
        std::os::unix::fs::symlink(root.join("target.txt"), root.join("link.txt"))
            .expect("create symlink");

        let result =
            open_regular_file(&root.join("link.txt"), "link.txt", "read link.txt").map(|_| ());

        assert!(result.is_err(), "the link was followed");
    }

    /// A FIFO opened without blocking is what the handle check meets when a
    /// file is swapped for one between the type check and the open.
    #[cfg(unix)]
    #[test]
    fn the_handle_check_refuses_a_fifo_opened_without_blocking() {
        use std::os::unix::fs::OpenOptionsExt as _;

        let dir = tempfile::tempdir().expect("tempdir");
        let fifo = dir.path().join("pipe");
        make_fifo(&fifo);
        let handle = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo)
            .expect("a FIFO opens for reading without a writer when non-blocking");

        let error = regular_length(&handle, "pipe", "read pipe").expect_err("a FIFO");

        assert_eq!(
            format!("{error:#}"),
            "gadget file `pipe` is not a regular file"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_fifo_named_manifest_is_refused_without_blocking() {
        let dir = tempfile::tempdir().expect("tempdir");
        make_fifo(&dir.path().join("manifest.toml"));
        let root = dir.path().to_path_buf();

        let result = answers_within(10, move || DirectorySource::open(&root).map(|_| ()));

        let error = result.expect_err("a FIFO is no manifest");
        assert!(
            format!("{error:#}").starts_with("read the manifest at "),
            "{error:#}"
        );
    }

    /// Serves zeros and counts how many it handed out.
    struct CountingZeros(std::sync::Arc<std::sync::atomic::AtomicU64>);

    impl std::io::Read for CountingZeros {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(0);
            self.0
                .fetch_add(buf.len() as u64, std::sync::atomic::Ordering::Relaxed);
            Ok(buf.len())
        }
    }

    #[test]
    fn a_capped_read_stops_asking_its_reader_one_byte_past_the_cap() {
        let served = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));

        let error = read_capped(
            &mut CountingZeros(served.clone()),
            "endless.bin",
            100,
            0,
            "read endless.bin",
        )
        .expect_err("an endless reader exceeds any cap");

        assert!(format!("{error:#}").contains("exceeds the 100-byte"));
        assert_eq!(served.load(std::sync::atomic::Ordering::Relaxed), 101);
    }
}
