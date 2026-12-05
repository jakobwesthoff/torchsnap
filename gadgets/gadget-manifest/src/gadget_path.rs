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
mod tests {
    use super::*;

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
}
