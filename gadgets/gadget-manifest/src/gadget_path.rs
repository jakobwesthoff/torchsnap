// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};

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
pub fn validate_gadget_path(path: &str) -> anyhow::Result<PathBuf> {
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

#[cfg(test)]
#[path = "gadget_path_tests.rs"]
mod tests;
