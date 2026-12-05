// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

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
