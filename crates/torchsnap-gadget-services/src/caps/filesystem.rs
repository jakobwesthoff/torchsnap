// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// FilesystemCap
//
// Read-only filesystem access capability. The gadget declares
// an allowlist of path patterns under `[permissions.filesystem]` in
// its manifest; the bridge expands `${...}` substitution
// variables, canonicalizes the static portion of each pattern,
// compiles them into a `GlobSet`, and passes the raw patterns
// to `FilesystemCap::new`.
//
// At runtime, `read_file` / `file_exists` / `metadata`
// canonicalize the request path and match the real path
// against the GlobSet. A pattern allows a request only if
// both have been resolved through symlinks; this is what
// makes "follow symlinks" safe, since a symlink inside an
// allowed location pointing outside the allow set is rejected
// after canonicalization. Torchsnap's own directories stay out of
// reach whatever the patterns say (`OwnFiles`).
//
// The file read and `std::fs::canonicalize` block the OS
// thread, so the public methods wrap the I/O in
// `tokio::task::block_in_place` to keep other guest tasks
// runnable while one gadget is reading.
// =========================================================

use std::borrow::Cow;

use std::path::{Path, PathBuf};

use crate::caps::file_pick::FilePicker;
use crate::gadget_source::path_safety::{Containment, lies_within};

use anyhow::Context as _;
use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

use torchsnap_base::app_dirs::OwnDir;
use torchsnap_base::fs_read::{self, FileReadError};
use torchsnap_base::paths::{PathResolver, Platform, is_for_other_system};
use torchsnap_base::time::unix_ms;
use torchsnap_gadget_manifest::PermissionError;
use torchsnap_gadget_ui::limits::MAX_READ_BYTES;

// =========================================================
// Error type
// =========================================================

/// Filesystem capability error. Mirrors the WIT `fs-error`
/// variants 1:1; the WASM bridge layer provides `From` impls
/// for the WIT type.
#[derive(Debug, thiserror::Error)]
pub enum FilesystemCapError {
    #[error("path not permitted: {0}")]
    Denied(String),
    #[error("invalid path: {0}")]
    InvalidPath(String),
    #[error("not found")]
    NotFound,
    #[error("io error")]
    Io(#[source] std::io::Error),
    /// The path names something that is not a regular file: a directory,
    /// a FIFO, a device.
    #[error("not a regular file")]
    NotAFile,
    /// The file is longer than the read cap.
    #[error("the file is longer than the {limit}-byte read limit")]
    TooLarge { limit: u64 },
    /// A view's call read a file that is not downloaded; reading it would
    /// hold the launcher until the download ends. The gadget's `update`
    /// that `to_gadget` reaches runs inside the same call, so the advice
    /// names a task of the gadget.
    #[error(
        "the file is in iCloud and not downloaded; read it in a task of the gadget, which a view starts through to_gadget"
    )]
    Dataless,
    /// The gadget holds as many open readers as it may.
    #[error("{limit} files are open for reading already; close one first")]
    TooManyOpen { limit: usize },
}

// =========================================================
// FileMetadata
// =========================================================

/// Metadata for a single file, returned by
/// `FilesystemCap::metadata`.
#[derive(Debug)]
pub struct FileMetadata {
    pub size: u64,
    pub modified_unix_ms: i64,
    pub is_symlink: bool,
}

// =========================================================
// OpenedFile
// =========================================================

/// The most readers a gadget holds open at a time.
pub const MAX_OPEN_READERS: usize = 8;

/// A regular file a gadget opened for reading in parts. It holds the file
/// itself, so a rename over its path changes nothing it reads. The place it
/// takes of the gadget's [`MAX_OPEN_READERS`] is free again when it drops.
#[derive(Debug)]
pub struct OpenedFile {
    file: std::fs::File,
    size: u64,
    modified_unix_ms: i64,
    _place: OpenPlace,
}

/// One of the places for open readers, given back on drop.
#[derive(Debug)]
struct OpenPlace(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Drop for OpenPlace {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

impl OpenedFile {
    /// The length of the file when it was opened.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The modification time of the file when it was opened.
    pub fn modified_unix_ms(&self) -> i64 {
        self.modified_unix_ms
    }

    /// Up to `max_bytes` from `offset`, which a read of the whole file
    /// would not take either when it passes the read cap: the same limit
    /// applies to one part. Fewer bytes only at the end of the file.
    pub fn read_at(&self, offset: u64, max_bytes: u32) -> Result<Vec<u8>, FilesystemCapError> {
        if u64::from(max_bytes) > MAX_READ_BYTES {
            return Err(FilesystemCapError::TooLarge {
                limit: MAX_READ_BYTES,
            });
        }
        let max = usize::try_from(max_bytes).expect("a read is at most the cap, which fits");
        tokio::task::block_in_place(|| {
            fs_read::read_range(&self.file, offset, max).map_err(FilesystemCapError::Io)
        })
    }
}

// =========================================================
// FsAllowlist (internal)
// =========================================================

/// Compiled fs allowlist for a single gadget instance.
///
/// `globset` is the matcher built from each pattern;
/// `canonical_patterns` is the human-readable form, retained
/// for diagnostics (e.g. logging which patterns a denied
/// request was checked against) and for the check of
/// `FilesystemCap::below_root` that every pattern stays
/// below its root.
#[derive(Debug)]
struct FsAllowlist {
    globset: GlobSet,
    #[cfg_attr(
        not(any(test, feature = "test-support")),
        expect(dead_code, reason = "only the tests' root check reads the patterns")
    )]
    canonical_patterns: Vec<String>,
    /// Torchsnap's own files, which no pattern reaches.
    own_files: OwnFiles,
    /// Where the files of the paths a gadget names are on disk.
    location: Box<dyn DiskLocation>,
}

impl FsAllowlist {
    /// The path on disk that a gadget's `path` names.
    fn on_disk<'a>(&self, path: &'a str) -> Cow<'a, Path> {
        self.location.on_disk(path)
    }
}

/// Torchsnap's own directories and the parts of them that belong to the
/// gadget.
///
/// The own directories hold the state of every other gadget, such as the
/// clipboard history with what the user copied, and the app's settings and
/// log. A wide pattern such as `${home}/**` covers them, while the install
/// review shows it as files of the user.
#[derive(Debug, Default)]
struct OwnFiles {
    directories: Vec<PathBuf>,
    /// The gadget's state directory and its package.
    of_the_gadget: Vec<PathBuf>,
}

impl OwnFiles {
    fn for_gadget(own_dirs: &[OwnDir], resolver: &impl PathResolver) -> Self {
        Self {
            directories: own_dirs.iter().map(|own| own.path().into()).collect(),
            of_the_gadget: ["gadget-data", "gadget-archive"]
                .into_iter()
                .filter_map(|name| resolver.resolve(name))
                .map(Path::to_path_buf)
                .collect(),
        }
    }

    /// Whether `path` belongs to Torchsnap and not to the gadget.
    /// Where that cannot be established for an own directory, it does.
    fn keep_out(&self, path: &Path) -> bool {
        let lies_in = |area: &PathBuf| lies_within(path, area);
        self.directories
            .iter()
            .any(|own| lies_in(own) != Containment::Outside)
            && !self
                .of_the_gadget
                .iter()
                .any(|area| lies_in(area) == Containment::Inside)
    }
}

/// Where the file of a path a gadget names is on disk.
trait DiskLocation: std::fmt::Debug + Send + Sync {
    fn on_disk<'a>(&self, path: &'a str) -> Cow<'a, Path>;
}

/// A path names the file of that path on the machine's disk.
#[derive(Debug)]
struct AsNamed;

impl DiskLocation for AsNamed {
    fn on_disk<'a>(&self, path: &'a str) -> Cow<'a, Path> {
        Cow::Borrowed(Path::new(path))
    }
}

/// Every path names the file of that path below the canonical directory
/// `root`, which a test makes into its own filesystem.
#[cfg(any(test, feature = "test-support"))]
#[derive(Debug)]
struct BelowRoot(PathBuf);

#[cfg(any(test, feature = "test-support"))]
impl DiskLocation for BelowRoot {
    fn on_disk<'a>(&self, path: &'a str) -> Cow<'a, Path> {
        Cow::Owned(self.0.join(path.trim_start_matches('/')))
    }
}

// =========================================================
// FilesystemCap
// =========================================================

pub struct FilesystemCap {
    allowlist: FsAllowlist,
    /// The panel of the gadget's `pick`, when the manifest sets it.
    pub(crate) picker: Option<FilePicker>,
    /// How many readers of this cap are open.
    open_readers: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl FilesystemCap {
    fn with(allowlist: FsAllowlist) -> Self {
        Self {
            allowlist,
            picker: None,
            open_readers: std::sync::Arc::default(),
        }
    }

    /// Lets the gadget ask the user for a file through `shell`
    /// (`[permissions.filesystem] pick = true`).
    #[must_use]
    pub fn with_file_picker(
        mut self,
        shell: std::sync::Arc<dyn crate::host_api::host::ShellServices>,
    ) -> Self {
        self.picker = Some(FilePicker::new(shell));
        self
    }

    /// Compile manifest `[permissions.filesystem] read = [...]`
    /// patterns into a capability. Each pattern is substituted
    /// via the resolver, canonicalized, and compiled into a
    /// `GlobSet`.
    ///
    /// `own_dirs` are Torchsnap's own directories. No pattern reaches into
    /// them, except to the gadget's own state and package.
    pub fn new(
        patterns: &[String],
        resolver: &impl PathResolver,
        own_dirs: &[OwnDir],
    ) -> anyhow::Result<Self> {
        let mut allowlist = compile_fs_patterns(patterns, resolver)?;
        allowlist.own_files = OwnFiles::for_gadget(own_dirs, resolver);
        Ok(Self::with(allowlist))
    }

    /// Like [`FilesystemCap::new`], with the whole filesystem moved below
    /// `root`: every pattern and every path a gadget asks for names the
    /// file of that path below `root`. A test makes a fixed absolute path
    /// such as an application's `Info.plist` exist this way, without the
    /// test machine's disk deciding the answer.
    ///
    /// The allowlist checks run unchanged on the paths below the root.
    /// Compiling resolves the symlinks of a pattern's fixed part, so a
    /// pattern whose compiled form does not lie below the canonical root
    /// (through a linked directory, or without a leading `/`) is refused.
    /// Every pattern then starts with the root, and a request that a
    /// symlink leads out of it matches none.
    #[cfg(any(test, feature = "test-support"))]
    pub fn below_root(
        patterns: &[String],
        resolver: &impl PathResolver,
        root: &Path,
    ) -> anyhow::Result<Self> {
        let root = std::fs::canonicalize(root)
            .with_context(|| format!("canonicalize the test root \"{}\"", root.display()))?;
        let text = root.to_str().context("read the test root as UTF-8")?;
        // The root's text goes in front of each pattern before the
        // pattern is substituted and compiled, so it must not read as a
        // variable or a glob there.
        if text.contains(['$', '*', '?', '[', ']', '{', '}']) {
            anyhow::bail!("the test root \"{text}\" holds a character the pattern syntax reads");
        }
        let rooted: Vec<String> = patterns
            .iter()
            .map(|pattern| format!("{text}{pattern}"))
            .collect();
        let mut allowlist = compile_fs_patterns(&rooted, resolver)?;
        let below = format!("{text}/");
        if let Some(outside) = allowlist
            .canonical_patterns
            .iter()
            .find(|pattern| !pattern.starts_with(&below))
        {
            anyhow::bail!("the pattern \"{outside}\" lies outside the test root \"{text}\"");
        }
        allowlist.location = Box::new(BelowRoot(root));
        Ok(Self::with(allowlist))
    }

    /// Read the contents of `path` if it passes validation
    /// and the allowlist gate. `refuse_dataless` refuses a file that is
    /// not downloaded instead of waiting for it.
    pub fn read_file(
        &self,
        path: &str,
        refuse_dataless: bool,
    ) -> Result<Vec<u8>, FilesystemCapError> {
        tokio::task::block_in_place(|| {
            let canonical = resolve_request(&self.allowlist, path)?;
            fs_read::read_regular_file(&canonical, MAX_READ_BYTES, refuse_dataless).map_err(
                |error| match error {
                    FileReadError::NotRegular => FilesystemCapError::NotAFile,
                    FileReadError::TooLarge { limit } => FilesystemCapError::TooLarge { limit },
                    FileReadError::Dataless => FilesystemCapError::Dataless,
                    FileReadError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        FilesystemCapError::NotFound
                    }
                    FileReadError::Io(e) => FilesystemCapError::Io(e),
                },
            )
        })
    }

    /// Open the regular file at `path` for reads in parts, under the checks
    /// of [`FilesystemCap::read_file`] except its size cap. The gadget
    /// holds at most [`MAX_OPEN_READERS`] of them.
    pub fn open_reader(
        &self,
        path: &str,
        refuse_dataless: bool,
    ) -> Result<OpenedFile, FilesystemCapError> {
        tokio::task::block_in_place(|| {
            let canonical = resolve_request(&self.allowlist, path)?;
            self.open_canonical(&canonical, refuse_dataless)
        })
    }

    /// Open the file the user picked in the system's file panel. The
    /// allowlist does not apply: the user's choice is the grant, and it
    /// covers this one file. The path is resolved first, since a pick may
    /// lead through a symlink (`~/Downloads` on a linked volume) and the
    /// open refuses to follow one. The rule that the path names a regular
    /// file and the gadget's limit of open readers are those of
    /// [`FilesystemCap::open_reader`].
    pub fn open_picked(&self, chosen: &Path) -> Result<OpenedFile, FilesystemCapError> {
        tokio::task::block_in_place(|| {
            let canonical = std::fs::canonicalize(chosen).map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => FilesystemCapError::NotFound,
                _ => FilesystemCapError::Io(error),
            })?;
            self.open_canonical(&canonical, false)
        })
    }

    /// Opens `canonical` and takes one of the gadget's places for open
    /// readers. The caller has resolved the path.
    fn open_canonical(
        &self,
        canonical: &Path,
        refuse_dataless: bool,
    ) -> Result<OpenedFile, FilesystemCapError> {
        let place = self.take_open_place()?;
        let (file, size) =
            fs_read::open_for_reading(canonical, refuse_dataless).map_err(|error| match error {
                FileReadError::NotRegular => FilesystemCapError::NotAFile,
                FileReadError::TooLarge { limit } => FilesystemCapError::TooLarge { limit },
                FileReadError::Dataless => FilesystemCapError::Dataless,
                FileReadError::Io(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    FilesystemCapError::NotFound
                }
                FileReadError::Io(e) => FilesystemCapError::Io(e),
            })?;
        let modified_unix_ms = file
            .metadata()
            .and_then(|metadata| metadata.modified())
            .map_or(0, unix_ms);
        Ok(OpenedFile {
            file,
            size,
            modified_unix_ms,
            _place: place,
        })
    }

    fn take_open_place(&self) -> Result<OpenPlace, FilesystemCapError> {
        use std::sync::atomic::Ordering;
        let taken = self.open_readers.fetch_add(1, Ordering::SeqCst);
        // The place is owned from here, so a refusal gives it back.
        let place = OpenPlace(std::sync::Arc::clone(&self.open_readers));
        if taken >= MAX_OPEN_READERS {
            drop(place);
            return Err(FilesystemCapError::TooManyOpen {
                limit: MAX_OPEN_READERS,
            });
        }
        Ok(place)
    }

    /// Check whether `path` exists and is permitted by the
    /// allowlist. Returns `false` for paths that fail
    /// validation, are not found, or are outside the
    /// allowlist.
    pub fn file_exists(&self, path: &str) -> bool {
        tokio::task::block_in_place(|| resolve_request(&self.allowlist, path).is_ok())
    }

    /// Return metadata for `path` if it passes validation
    /// and the allowlist gate.
    pub fn metadata(&self, path: &str) -> Result<FileMetadata, FilesystemCapError> {
        tokio::task::block_in_place(|| {
            let is_symlink = std::fs::symlink_metadata(self.allowlist.on_disk(path))
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false);

            let canonical = resolve_request(&self.allowlist, path)?;
            let meta = std::fs::metadata(&canonical).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => FilesystemCapError::NotFound,
                _ => FilesystemCapError::Io(e),
            })?;

            let modified_unix_ms = meta.modified().map_or(0, unix_ms);

            Ok(FileMetadata {
                size: meta.len(),
                modified_unix_ms,
                is_symlink,
            })
        })
    }
}

// =========================================================
// Internal helpers
// =========================================================

/// Compile a manifest's `read = [...]` patterns into a
/// `FsAllowlist`. Called by `FilesystemCap::new`.
///
/// A pattern `is_for_other_system` names foreign on the running system
/// is left out, so it matches nothing. For each other pattern:
/// 1. Substitute `${...}` tokens via the resolver.
/// 2. Canonicalize the static prefix (everything up to the
///    first glob metacharacter), walking up through
///    non-existent components until an existing ancestor is
///    found. This resolves OS-level symlinks like macOS's
///    `/var → /private/var` so runtime canonicalize results
///    match patterns the manifest spelled with `/var`.
/// 3. Re-prepend the canonicalized prefix to the glob suffix.
/// 4. Compile with `literal_separator(true)` so `*` does not
///    cross `/`.
///
/// Patterns with traversal segments (`..`, `.`) or
/// unsupported glob metacharacters are rejected by the
/// manifest validator before this point — see
/// `validate_fs_pattern` in `manifest.rs`.
fn compile_fs_patterns(
    patterns: &[String],
    resolver: &impl PathResolver,
) -> anyhow::Result<FsAllowlist> {
    let mut builder = GlobSetBuilder::new();
    let mut canonical_patterns = Vec::with_capacity(patterns.len());

    for pattern in patterns {
        // The install review sets a pattern for another system aside, so
        // the user never confirms it as a grant here. It grants nothing
        // here either, even where a directory of that name exists, such
        // as a `~/Library` a Linux user created.
        if is_for_other_system(pattern, Platform::current()) {
            continue;
        }
        let substituted = resolver.substitute_variables(pattern).map_err(|source| {
            PermissionError::PatternSubstitutionFailed {
                pattern: pattern.clone(),
                source,
            }
        })?;

        // Reject unsupported glob shapes against the
        // post-substitution form so the check sees the actual
        // characters the GlobSet would compile, with no
        // `${...}` tokens to work around.
        if let Some(ch) = substituted
            .chars()
            .find(|c| matches!(c, '?' | '[' | ']' | '{' | '}'))
        {
            return Err(PermissionError::UnsupportedGlobCharacter {
                pattern: pattern.clone(),
                character: ch,
            }
            .into());
        }

        // Escaping stays off so that `${home}/.ss\h/**` cannot reach `.ssh`:
        // the install review decides from the text of a pattern which
        // files it can match, and it reads a backslash as an ordinary
        // character. On Windows globset reads a backslash as a separator
        // either way.
        let canonical = canonicalize_pattern(&substituted);
        let glob = GlobBuilder::new(&canonical)
            .literal_separator(true)
            .backslash_escape(false)
            .build()
            .map_err(|source| PermissionError::PatternNotAGlob {
                pattern: pattern.clone(),
                resolved: canonical.clone(),
                source,
            })?;
        builder.add(glob);
        canonical_patterns.push(canonical);
    }

    let globset = builder
        .build()
        .context("assemble the `[permissions.filesystem]` glob set")?;

    Ok(FsAllowlist {
        globset,
        canonical_patterns,
        own_files: OwnFiles::default(),
        location: Box::new(AsNamed),
    })
}

/// Canonicalize the static prefix of `pattern` so the result
/// reflects real OS paths (resolving symlinks like macOS's
/// `/var → /private/var`). Glob metacharacters in the suffix
/// are preserved verbatim.
///
/// If the pattern's deepest existing ancestor cannot be
/// canonicalized (filesystem error, weird permissions), the
/// original pattern is returned unchanged — better to compile
/// a possibly-non-matching glob than to fail manifest load on
/// a transient filesystem state.
fn canonicalize_pattern(pattern: &str) -> String {
    // Split at the deepest path separator before any glob
    // metacharacter. The slash stays with the glob suffix so
    // re-joining doesn't have to insert one back.
    let glob_meta_at = pattern.find(['*', '?', '[', ']', '{', '}']);
    let static_end = match glob_meta_at {
        None => pattern.len(),
        Some(meta) => match pattern[..meta].rfind('/') {
            Some(0) => 1, // pattern like `/*.txt`: keep the root
            Some(slash) => slash,
            None => return pattern.to_string(),
        },
    };
    let (static_part, glob_part) = pattern.split_at(static_end);

    if static_part.is_empty() {
        return pattern.to_string();
    }

    // Walk up from the static portion until we hit an
    // existing ancestor. Components stripped along the way
    // accumulate as the suffix to re-attach after canonicalization.
    let static_path = PathBuf::from(static_part);
    let mut existing = static_path.as_path();
    let mut suffix_components: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        let Some(name) = existing.file_name() else {
            return pattern.to_string();
        };
        suffix_components.push(name.to_os_string());
        let Some(parent) = existing.parent() else {
            return pattern.to_string();
        };
        if parent == existing {
            return pattern.to_string();
        }
        existing = parent;
    }

    let Ok(canonical) = std::fs::canonicalize(existing) else {
        return pattern.to_string();
    };

    let mut resolved = canonical;
    for component in suffix_components.iter().rev() {
        resolved.push(component);
    }

    format!("{}{}", resolved.display(), glob_part)
}

/// Reject syntactically invalid request paths. The fs API
/// requires absolute, canonical-shape paths from gadgets —
/// `..` / `.` / `//` segments are refused before any I/O.
fn validate_request_path(path: &str) -> Result<(), FilesystemCapError> {
    if path.is_empty() {
        return Err(FilesystemCapError::InvalidPath("empty".into()));
    }
    if path.contains('\0') {
        return Err(FilesystemCapError::InvalidPath("contains NUL".into()));
    }
    if !Path::new(path).is_absolute() {
        return Err(FilesystemCapError::InvalidPath("must be absolute".into()));
    }
    if path.contains("//") {
        return Err(FilesystemCapError::InvalidPath(
            "contains `//` segment".into(),
        ));
    }
    for segment in path.split('/') {
        if segment == ".." || segment == "." {
            return Err(FilesystemCapError::InvalidPath(format!(
                "contains `{segment}` traversal segment"
            )));
        }
    }
    Ok(())
}

/// Validate a request path and resolve it through the
/// allowlist gate. Returns the canonicalized real path on
/// success; the variant returned on failure tells the caller
/// whether to surface `not-found`, `denied`, etc.
fn resolve_request(allowlist: &FsAllowlist, path: &str) -> Result<PathBuf, FilesystemCapError> {
    validate_request_path(path)?;

    let canonical = match std::fs::canonicalize(allowlist.on_disk(path)) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(FilesystemCapError::NotFound);
        }
        Err(e) => return Err(FilesystemCapError::Io(e)),
    };

    if !allowlist.globset.is_match(&canonical) {
        // The message names no path: the one a gadget asked for can come from
        // what a person typed, and the text reaches the log file.
        return Err(FilesystemCapError::Denied(
            "the path is outside the paths the gadget may use".into(),
        ));
    }

    if allowlist.own_files.keep_out(&canonical) {
        return Err(FilesystemCapError::Denied(
            "the path lies in Torchsnap's own files".into(),
        ));
    }

    Ok(canonical)
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "filesystem_tests.rs"]
mod tests;
