// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

/// Touch a file with minimal zero-byte content. Enough
/// to register as a `.torchsnap` for scanning — these
/// tests don't open the archive, only list it.
fn touch(path: &Path) {
    std::fs::write(path, []).expect("write stub file");
}

/// Create a directory-form gadget with a minimal
/// manifest.toml so the scanner recognizes it.
fn make_dir_gadget(root: &Path, name: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).expect("mkdir");
    std::fs::write(dir.join("manifest.toml"), "[gadget]\n").expect("write manifest");
}

#[test]
fn scan_returns_empty_when_root_is_missing() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let missing = tmp.path().join("does-not-exist");
    assert!(scan_gadget_entries(&missing, GadgetSourceKind::User).is_empty());
}

#[test]
fn scan_returns_empty_when_root_is_empty() {
    let tmp = tempfile::tempdir().expect("tempdir");
    assert!(scan_gadget_entries(tmp.path(), GadgetSourceKind::User).is_empty());
}

#[test]
fn scan_finds_archive_entries() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("alpha.torchsnap"));
    touch(&tmp.path().join("beta.torchsnap"));

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::User);
    let names: Vec<String> = entries
        .iter()
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"alpha.torchsnap".to_string()));
    assert!(names.contains(&"beta.torchsnap".to_string()));
}

#[test]
fn scan_finds_directory_gadgets() {
    let tmp = tempfile::tempdir().expect("tempdir");
    make_dir_gadget(tmp.path(), "alpha");
    make_dir_gadget(tmp.path(), "beta");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::User);
    assert_eq!(entries.len(), 2);
}

#[test]
fn scan_skips_directories_without_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(tmp.path().join("not-a-gadget")).expect("mkdir");
    assert!(scan_gadget_entries(tmp.path(), GadgetSourceKind::User).is_empty());
}

#[test]
fn scan_skips_unrelated_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("README.md"));
    touch(&tmp.path().join("notes.txt"));
    assert!(scan_gadget_entries(tmp.path(), GadgetSourceKind::User).is_empty());
}

/// Outside the dev root, an archive wins over a directory
/// with the same stem.
#[test]
fn archive_wins_over_sibling_directory_with_same_stem() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("app-torchsnap-calculator.torchsnap"));
    make_dir_gadget(tmp.path(), "app-torchsnap-calculator");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::User);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].file_name().and_then(|n| n.to_str()),
        Some("app-torchsnap-calculator.torchsnap")
    );
}

/// The System root keeps the archive as the User root does.
#[test]
fn archive_wins_over_sibling_directory_in_the_system_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("app-torchsnap-calculator.torchsnap"));
    make_dir_gadget(tmp.path(), "app-torchsnap-calculator");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::System);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].file_name().and_then(|n| n.to_str()),
        Some("app-torchsnap-calculator.torchsnap")
    );
}

/// In the dev root the directory is the working copy that
/// `just build-gadget` writes, so it wins over an archive with
/// its name.
#[test]
fn directory_wins_over_sibling_archive_in_the_dev_root() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("app-torchsnap-calculator.torchsnap"));
    make_dir_gadget(tmp.path(), "app-torchsnap-calculator");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::Dev);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].file_name().and_then(|n| n.to_str()),
        Some("app-torchsnap-calculator")
    );
}

/// In the dev root an archive without a sibling directory
/// still loads, as does a directory without an archive.
#[test]
fn dev_root_keeps_an_archive_without_a_sibling_directory() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("archive-only.torchsnap"));
    make_dir_gadget(tmp.path(), "dir-only");

    let mut names: Vec<String> = scan_gadget_entries(tmp.path(), GadgetSourceKind::Dev)
        .iter()
        .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
        .collect();
    names.sort();
    assert_eq!(names, ["archive-only.torchsnap", "dir-only"]);
}

/// A directory without a manifest is no gadget, so in the dev
/// root it doesn't hide an archive with its name.
#[test]
fn dev_root_keeps_an_archive_beside_a_directory_without_manifest() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("app-torchsnap-calculator.torchsnap"));
    std::fs::create_dir_all(tmp.path().join("app-torchsnap-calculator")).expect("mkdir");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::Dev);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].file_name().and_then(|n| n.to_str()),
        Some("app-torchsnap-calculator.torchsnap")
    );
}

/// An archive whose stem does *not* match any sibling
/// directory leaves other directory gadgets untouched.
#[test]
fn archive_without_matching_directory_does_not_block_other_dirs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    touch(&tmp.path().join("archive-only.torchsnap"));
    make_dir_gadget(tmp.path(), "dir-only");

    let entries = scan_gadget_entries(tmp.path(), GadgetSourceKind::User);
    assert_eq!(entries.len(), 2);
}

#[test]
fn enumerate_returns_empty_when_no_roots_exist() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let app_data = tmp.path().join("app-data");
    std::fs::create_dir_all(&app_data).expect("mkdir");
    // No gadgets/ subdir under app_data; no resource dir.
    let roots = enumerate_search_roots(None, &app_data);
    // In debug builds the dev root may still resolve if the
    // test is run from the torchsnap workspace, so accept
    // either 0 or 1 (Dev) roots here.
    assert!(
        roots.is_empty() || roots.iter().all(|(k, _)| *k == GadgetSourceKind::Dev),
        "unexpected non-dev root: {roots:?}"
    );
}

#[test]
fn enumerate_includes_system_when_resource_gadgets_exists() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let resource = tmp.path().join("res");
    let resource_gadgets = resource.join("gadgets");
    std::fs::create_dir_all(&resource_gadgets).expect("mkdir");
    let app_data = tmp.path().join("app-data");
    std::fs::create_dir_all(&app_data).expect("mkdir");

    let roots = enumerate_search_roots(Some(&resource), &app_data);
    let kinds: Vec<GadgetSourceKind> = roots.iter().map(|(k, _)| *k).collect();
    assert!(
        kinds.contains(&GadgetSourceKind::System),
        "System root missing from {roots:?}"
    );
}

#[test]
fn enumerate_includes_user_when_app_data_gadgets_exists() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let app_data = tmp.path().join("app-data");
    std::fs::create_dir_all(app_data.join("gadgets")).expect("mkdir");

    let roots = enumerate_search_roots(None, &app_data);
    let kinds: Vec<GadgetSourceKind> = roots.iter().map(|(k, _)| *k).collect();
    assert!(
        kinds.contains(&GadgetSourceKind::User),
        "User root missing from {roots:?}"
    );
}

/// Precedence of the returned roots is load-bearing for
/// collision handling: the loader processes them in order
/// and the *first* occurrence of a gadget id wins.
/// System must therefore precede Dev and User when all
/// three are present.
#[test]
fn enumerate_orders_system_before_user() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let resource = tmp.path().join("res");
    std::fs::create_dir_all(resource.join("gadgets")).expect("mkdir");
    let app_data = tmp.path().join("app-data");
    std::fs::create_dir_all(app_data.join("gadgets")).expect("mkdir");

    let roots = enumerate_search_roots(Some(&resource), &app_data);
    let system_idx = roots
        .iter()
        .position(|(k, _)| *k == GadgetSourceKind::System);
    let user_idx = roots.iter().position(|(k, _)| *k == GadgetSourceKind::User);
    assert!(system_idx.is_some() && user_idx.is_some());
    assert!(system_idx < user_idx, "System must precede User");
}

#[test]
fn enumerate_skips_system_when_resource_dir_lacks_gadgets_subdir() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let resource = tmp.path().join("res");
    std::fs::create_dir_all(&resource).expect("mkdir");
    // resource/gadgets is intentionally absent.
    let app_data = tmp.path().join("app-data");
    std::fs::create_dir_all(&app_data).expect("mkdir");

    let roots = enumerate_search_roots(Some(&resource), &app_data);
    assert!(
        roots.iter().all(|(k, _)| *k != GadgetSourceKind::System),
        "System should not be included when res/gadgets is missing"
    );
}
