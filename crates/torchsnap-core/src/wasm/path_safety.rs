// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Path Safety
//
// Shared helper for "is this candidate path inside this
// declared root?" checks. Used by the argv matcher's
// `path-under` constraint, by the command capability for a
// call's working directory against the rule's `cwd` root, by
// `DirectorySource` for every file it
// reads from a gadget directory (`existing_under_root`), and
// (future) by bundled-executable path resolution.
//
// The check supports candidates that do not yet exist: the
// deepest existing ancestor is canonicalized so symlinks
// along that chain cannot be used to escape, and the
// remaining lexical tail is appended to the canonical
// ancestor. The lexical pre-pass strips `.` and `..`
// components so the tail can never escape upward. A symlink
// counts as existing even when its target does not, so a
// dangling link is never skipped as part of the tail; it is
// rejected instead.
//
// `validate_gadget_path` in `source.rs` is the lexical-only
// check for manifest-relative paths, which archives need since
// they have no filesystem to touch. `DirectorySource` runs it
// first and this helper second.
// =========================================================

use std::path::{Component, Path, PathBuf};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum PathError {
    /// `candidate` was a relative path. Callers must pass
    /// absolute paths so canonicalization does not silently
    /// resolve against the host's cwd.
    #[error("candidate path is not absolute: {0}")]
    CandidateNotAbsolute(PathBuf),

    /// `root` was a relative path. Same rationale as above.
    #[error("root path is not absolute: {0}")]
    RootNotAbsolute(PathBuf),

    /// `root` could not be canonicalized — typically because
    /// the directory does not exist. The check is meaningless
    /// without a real root.
    #[error("root path `{root}` could not be canonicalized")]
    RootCanonicalize {
        root: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// The deepest existing ancestor of the candidate could
    /// not be canonicalized (filesystem error other than the
    /// non-existence we walk past). Distinct from
    /// `EscapesRoot` so callers can distinguish "I/O failed"
    /// from "this path is outside its declared root".
    #[error("candidate path canonicalization failed")]
    CandidateCanonicalize(#[source] std::io::Error),

    /// A symlink on the candidate path points at something that
    /// does not exist. Its target cannot be canonicalized and
    /// checked against the root, and writing to the path would
    /// create the target wherever the link points, so the path is
    /// rejected whatever the target. Carries the link's path.
    #[error("path `{0}` goes through a symlink whose target does not exist")]
    DanglingSymlink(PathBuf),

    /// The canonicalized candidate does not lie under the
    /// canonicalized root. The actual resolved path is
    /// included to make manifest-time errors actionable.
    #[error("path `{resolved}` escapes its declared root")]
    EscapesRoot { resolved: PathBuf },
}

/// Resolve `candidate` against `root` and confirm it lies
/// inside the canonicalized root. Returns the canonical
/// candidate path.
///
/// Algorithm:
///
/// 1. Both inputs must be absolute. Relative paths would
///    canonicalize against the host cwd, which has no
///    meaningful relationship to the gadget's view of the
///    filesystem.
/// 2. Lexically resolve `.` and `..` in the candidate
///    (purely string-level, no fs touch). This means a
///    candidate like `/a/b/../c` becomes `/a/c` even if
///    `/a/b` does not exist.
/// 3. Canonicalize the root. The root is required to exist
///    — the check is meaningless if it does not.
/// 4. Walk up the candidate to find the deepest existing
///    ancestor, where a symlink exists even if its target
///    does not. Canonicalize that; a dangling symlink fails
///    here and is reported as `DanglingSymlink`. Re-attach
///    the still-unresolved tail (which after step 2 contains
///    only plain `Normal` components, so it cannot escape).
/// 5. Compare the canonical resolved path against the
///    canonical root via `starts_with`.
///
/// Supports candidates that do not exist: only the
/// deepest existing ancestor is canonicalized; the
/// remaining tail is treated lexically. This matches the
/// security guarantee plain `fs::canonicalize` would give
/// us for existing files and extends it to allow the
/// "scaffold-this-path-later" case used by future
/// bundled-binary support.
pub fn canonical_under_root(candidate: &Path, root: &Path) -> Result<PathBuf, PathError> {
    resolve_under_root(candidate, root).map(|(resolved, _exists)| resolved)
}

/// [`canonical_under_root`] for a candidate that must exist, such
/// as a file about to be read. Returns `Ok(None)` when it does not
/// exist, including a symlink whose target is missing, so the
/// caller reports "not found" without touching the path again.
/// Every returned path is fully canonical, and a candidate that
/// resolves outside the root is `EscapesRoot` whether or not it
/// exists.
pub fn existing_under_root(candidate: &Path, root: &Path) -> Result<Option<PathBuf>, PathError> {
    match resolve_under_root(candidate, root) {
        Ok((resolved, true)) => Ok(Some(resolved)),
        Ok((_, false)) | Err(PathError::DanglingSymlink(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The resolution behind both public helpers. The flag reports
/// whether the whole candidate exists, which is the case when no
/// lexical tail was left after the deepest existing ancestor.
fn resolve_under_root(candidate: &Path, root: &Path) -> Result<(PathBuf, bool), PathError> {
    if !candidate.is_absolute() {
        return Err(PathError::CandidateNotAbsolute(candidate.to_path_buf()));
    }
    if !root.is_absolute() {
        return Err(PathError::RootNotAbsolute(root.to_path_buf()));
    }

    let canonical_root = root
        .canonicalize()
        .map_err(|source| PathError::RootCanonicalize {
            root: root.to_path_buf(),
            source,
        })?;

    let lexical = lexically_normalize(candidate);
    let (existing_ancestor, tail) = split_at_existing_ancestor(&lexical);

    let canonical_existing = existing_ancestor.canonicalize().map_err(|source| {
        let is_symlink = existing_ancestor
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink());
        if is_symlink && source.kind() == std::io::ErrorKind::NotFound {
            PathError::DanglingSymlink(existing_ancestor.clone())
        } else {
            PathError::CandidateCanonicalize(source)
        }
    })?;

    let exists = tail.as_os_str().is_empty();
    let resolved = if exists {
        canonical_existing
    } else {
        canonical_existing.join(&tail)
    };

    if !resolved.starts_with(&canonical_root) {
        return Err(PathError::EscapesRoot { resolved });
    }

    Ok((resolved, exists))
}

/// Where a path lies relative to an area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Containment {
    Inside,
    Outside,
    /// The relation could not be established, for example through a
    /// symlink whose target does not exist. Carries the reason.
    Undetermined(String),
}

/// Whether `candidate` is `area` or lies below it. Both paths are
/// resolved the same way: `.` and `..` lexically, then the deepest
/// existing ancestor canonicalized and the rest appended.
///
/// macOS-specific: components are compared ignoring case, as on the
/// default case-insensitive APFS, where a canonical existing prefix
/// already has the on-disk case but a not-yet-existing tail may not.
/// On a case-sensitive file system this can only report `Inside` for a
/// path that is not, which errs toward denying. Other platforms need
/// their own choice (todo
/// `01M5DN71VBN0H0AVSQT2GMDK49-decide-how-command-confinement-works-on-linux-and-windows.md`).
pub fn lies_within(candidate: &Path, area: &Path) -> Containment {
    let (candidate, area) = match (
        resolve_for_comparison(candidate),
        resolve_for_comparison(area),
    ) {
        (Ok(candidate), Ok(area)) => (candidate, area),
        (Err(reason), _) | (_, Err(reason)) => return Containment::Undetermined(reason),
    };
    let mut candidate_components = candidate.components();
    let inside = area.components().all(|area_component| {
        candidate_components
            .next()
            .is_some_and(|component| same_component(component, area_component))
    });
    if inside {
        Containment::Inside
    } else {
        Containment::Outside
    }
}

fn resolve_for_comparison(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("\"{}\" is not absolute", path.display()));
    }
    let lexical = lexically_normalize(path);
    let (existing, tail) = split_at_existing_ancestor(&lexical);
    let canonical = existing
        .canonicalize()
        .map_err(|e| format!("cannot resolve \"{}\": {e}", existing.display()))?;
    Ok(if tail.as_os_str().is_empty() {
        canonical
    } else {
        canonical.join(tail)
    })
}

fn same_component(a: Component<'_>, b: Component<'_>) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// Lexical resolution of `.` and `..` components. Operates
/// purely on the path string — does not consult the
/// filesystem. The result still contains the same prefix
/// kind (root / drive prefix) as the input.
///
/// `..` consumes the previous `Normal` component; if the
/// path begins with `..` (relative path) the component is
/// preserved. We're called only on absolute paths so this
/// degenerate case is never reached in practice, but the
/// implementation stays conservative.
fn lexically_normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !result.pop() {
                    result.push(Component::ParentDir);
                }
            }
            other => result.push(other),
        }
    }
    result
}

/// Walk up `path` until an existing ancestor is found.
/// Returns `(existing_ancestor, tail)` such that
/// `existing_ancestor.join(&tail)` reproduces `path`. If
/// the full path exists, `tail` is empty.
///
/// Existence is checked without following symlinks: a
/// dangling symlink is an existing entry, so it ends the walk
/// and reaches canonicalization instead of hiding in the tail.
///
/// For absolute paths the loop is guaranteed to terminate
/// at the root component (which always exists on every
/// supported platform).
fn split_at_existing_ancestor(path: &Path) -> (PathBuf, PathBuf) {
    let mut existing = path.to_path_buf();
    let mut tail = PathBuf::new();

    while existing.symlink_metadata().is_err() {
        let Some(name) = existing.file_name().map(|n| n.to_owned()) else {
            // Reached root or a path that has no file name
            // (e.g. `/` itself). Stop walking; tail carries
            // whatever we've accumulated.
            break;
        };
        let parent = existing
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();

        tail = if tail.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            let mut combined = PathBuf::from(name);
            combined.push(&tail);
            combined
        };
        existing = parent;
    }

    (existing, tail)
}

#[cfg(test)]
#[path = "path_safety_tests.rs"]
mod tests;
