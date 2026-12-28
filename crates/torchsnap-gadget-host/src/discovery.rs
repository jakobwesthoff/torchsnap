// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Gadget Discovery
//
// Enumerates the search roots the host scans at startup and
// lists the gadget entries (archive files and gadget
// directories) within each root.
//
// Three roots are considered, in precedence order:
//
// 1. **System** — `<resource_dir>/gadgets/`, populated by
//    `tools/bundle-app` from the `target/bundled-gadgets/`
//    staging dir. Only gadgets listed in
//    `gadgets/bundled.toml` end up here.
// 2. **Dev** — `<CARGO_MANIFEST_DIR>/../../gadgets/` in debug
//    builds. Tags gadgets `GadgetSourceKind::Dev` so the
//    Gadgets settings page can badge them accordingly.
//    Completely elided from release builds via
//    `cfg(debug_assertions)`.
// 3. **User** — `<app_data_dir>/gadgets/`, where
//    user-installed `.torchsnap` archives (and optional
//    directory-form gadgets for development) live.
//
// Within one root, an archive and a sibling directory with
// the same stem are one gadget, and only one of them loads.
// In the System and User roots the archive wins, so
// `app-torchsnap-calculator.torchsnap` shadows `app-torchsnap-calculator/`. In the Dev
// root the directory wins: it is the working copy that
// `just build-gadget` writes, and an archive beside it is
// whatever `just bundle-gadget` packed last. Collisions
// *across* roots are handled by the caller
// (`load_wasm_gadgets` in `gadget_loader.rs`): the earlier
// root wins and a warning is logged.
// =========================================================

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;

/// Build the ordered list of `(kind, path)` roots the loader
/// should scan. Caller passes the resolved `resource_dir` and
/// `app_data_dir`; the dev path is inlined from
/// `CARGO_MANIFEST_DIR` and only appears in debug builds.
///
/// Missing directories are simply omitted — a release build
/// without any user gadgets yet, or a dev checkout without a
/// sibling `gadgets/` directory, both produce a non-empty but
/// possibly shorter root list. The caller treats an empty
/// root list as "no gadgets to load" rather than an error.
pub fn enumerate_search_roots(
    resource_dir: Option<&Path>,
    app_data_dir: &Path,
) -> Vec<(GadgetSourceKind, PathBuf)> {
    let mut roots: Vec<(GadgetSourceKind, PathBuf)> = Vec::new();

    // System: gadgets bundled into the app's resources at build
    // time. Release builds always expose a resource_dir; debug
    // builds may not have one, in which case System is absent.
    if let Some(res) = resource_dir {
        let res_gadgets = res.join("gadgets");
        if res_gadgets.is_dir() {
            roots.push((GadgetSourceKind::System, res_gadgets));
        }
    }

    // Dev: repo-relative gadget sources. Debug builds only —
    // `#[cfg(debug_assertions)]` strips this branch entirely
    // from release artifacts so a stray path at a production
    // user's CARGO_MANIFEST_DIR could never accidentally
    // activate.
    #[cfg(debug_assertions)]
    {
        let dev_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gadgets");
        if dev_dir.is_dir() {
            roots.push((GadgetSourceKind::Dev, dev_dir));
        }
    }

    // User: install target for `.torchsnap` files dropped via
    // the Gadgets settings panel. Always scanned (when the
    // directory exists); users can have gadgets regardless of
    // build profile.
    let user_gadgets = app_data_dir.join("gadgets");
    if user_gadgets.is_dir() {
        roots.push((GadgetSourceKind::User, user_gadgets));
    }

    roots
}

/// List every gadget entry inside a single root of the given
/// kind, applying the root's precedence between an archive and
/// a directory with the same stem. Returns an empty list when
/// the root does not exist or is not readable — a missing root
/// is not an error.
///
/// An entry is one of:
///
/// - A `.torchsnap` archive file at the root (any extension
///   other than `.torchsnap` is skipped).
/// - A directory at the root containing a `manifest.toml` at
///   its top level (plain directories without a manifest are
///   not gadgets and are skipped).
///
/// When both forms coexist (`foo.torchsnap` alongside
/// `foo/`), the Dev root keeps the directory and every other
/// root keeps the archive.
pub fn scan_gadget_entries(root: &Path, kind: GadgetSourceKind) -> Vec<PathBuf> {
    let read_dir = match std::fs::read_dir(root) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };

    let all_entries: Vec<PathBuf> = read_dir.flatten().map(|entry| entry.path()).collect();

    // Sort the root's contents into the two forms first, so the
    // precedence below can look up a name in the other form.
    let archives: Vec<(OsString, &PathBuf)> = all_entries
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "torchsnap") && path.is_file())
        .filter_map(|path| Some((path.file_stem()?.to_os_string(), path)))
        .collect();
    let directories: Vec<(OsString, &PathBuf)> = all_entries
        .iter()
        .filter(|path| path.is_dir() && path.join("manifest.toml").exists())
        .filter_map(|path| Some((path.file_name()?.to_os_string(), path)))
        .collect();

    // Only one form of a name loads: the directory in the Dev
    // root, the archive everywhere else.
    let directory_wins = kind == GadgetSourceKind::Dev;
    let archive_names: HashSet<&OsString> = archives.iter().map(|(name, _)| name).collect();
    let directory_names: HashSet<&OsString> = directories.iter().map(|(name, _)| name).collect();

    let kept_archives = archives
        .iter()
        .filter(|(name, _)| !(directory_wins && directory_names.contains(name)));
    let kept_directories = directories
        .iter()
        .filter(|(name, _)| directory_wins || !archive_names.contains(name));
    kept_archives
        .chain(kept_directories)
        .map(|(_, path)| (*path).clone())
        .collect()
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
