// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use torchsnap_gadget_manifest::test_support::gid;

use super::*;

const NEW_ID: &str = "app-torchsnap-clipboard-manager";
const OLD_ID: &str = "clipboard-manager";

/// What the history of the app's releases up to 0.19.0-beta.1 left in a
/// state tree.
const HISTORY: [&str; 4] = [
    "sql/clipboard.sqlite3",
    "sql/clipboard.sqlite3-wal",
    "sql/clipboard.sqlite3-shm",
    "files/ab/abcdef.png",
];

/// Files that stand beside the history and stay.
const OTHERS: [&str; 4] = [
    "sql/storage.sqlite3",
    "sql/storage.sqlite3-wal",
    "sql/clipboard.sqlite3.bak",
    "notes.txt",
];

fn temp_paths() -> (tempfile::TempDir, InstallPaths) {
    let root = tempfile::tempdir().expect("create temp app data dir");
    let paths = InstallPaths::new(root.path(), &root.path().join("cache"));
    (root, paths)
}

fn write(path: &Path) {
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create the folders");
    std::fs::write(path, b"x").expect("write the file");
}

/// The names of `files` that exist in the state tree of `id`.
fn existing<'a>(paths: &InstallPaths, id: &str, files: &[&'a str]) -> Vec<&'a str> {
    let home = paths.home(&gid(id));
    files
        .iter()
        .copied()
        .filter(|file| home.join(file).exists())
        .collect()
}

fn fill(paths: &InstallPaths, id: &str) {
    for file in HISTORY.iter().chain(&OTHERS) {
        write(&paths.home(&gid(id)).join(file));
    }
}

#[test]
fn the_history_of_both_ids_goes_and_everything_else_stays() {
    let (_root, paths) = temp_paths();
    for id in [NEW_ID, OLD_ID, "app-torchsnap-calculator"] {
        fill(&paths, id);
    }

    let deleted = delete_native_clipboard_history(&paths).expect("the history goes");

    assert!(deleted);
    for id in [NEW_ID, OLD_ID] {
        assert_eq!(existing(&paths, id, &HISTORY), Vec::<&str>::new(), "{id}");
        assert!(!paths.home(&gid(id)).join("files").exists(), "{id}");
        assert_eq!(existing(&paths, id, &OTHERS), OTHERS, "{id}");
    }
    let other_gadget = "app-torchsnap-calculator";
    assert_eq!(existing(&paths, other_gadget, &HISTORY), HISTORY);
}

/// Each of the four alone counts, so that a start which stopped half way
/// finishes and says so.
#[test]
fn one_file_left_of_the_history_is_deleted_and_counts() {
    for file in HISTORY {
        let (_root, paths) = temp_paths();
        write(&paths.home(&gid(NEW_ID)).join(file));

        let deleted = delete_native_clipboard_history(&paths).expect("the file goes");

        assert!(deleted, "{file}");
        assert_eq!(existing(&paths, NEW_ID, &[file]), Vec::<&str>::new());
    }
}

#[test]
fn a_profile_without_the_history_is_no_error() {
    let (_root, paths) = temp_paths();
    assert!(!delete_native_clipboard_history(&paths).expect("no state tree"));

    write(&paths.home(&gid(NEW_ID)).join("sql/storage.sqlite3"));
    assert!(!delete_native_clipboard_history(&paths).expect("only the gadget's database"));
    assert_eq!(
        existing(&paths, NEW_ID, &["sql/storage.sqlite3"]),
        ["sql/storage.sqlite3"]
    );
}

/// A folder where the database should be cannot be removed as a file, also
/// not by root.
#[test]
fn a_file_that_cannot_be_deleted_is_an_error_and_the_others_go() {
    let (_root, paths) = temp_paths();
    fill(&paths, OLD_ID);
    fill(&paths, NEW_ID);
    let stuck = paths.home(&gid(NEW_ID)).join("sql/clipboard.sqlite3");
    std::fs::remove_file(&stuck).expect("remove the database");
    std::fs::create_dir(&stuck).expect("a folder in its place");

    let error = delete_native_clipboard_history(&paths).expect_err("the folder stays");

    assert!(
        format!("{error:#}").contains(&stuck.display().to_string()),
        "{error:#}"
    );
    assert_eq!(
        existing(&paths, NEW_ID, &HISTORY),
        ["sql/clipboard.sqlite3"]
    );
    assert_eq!(existing(&paths, OLD_ID, &HISTORY), Vec::<&str>::new());

    std::fs::remove_dir(&stuck).expect("remove the folder");
    write(&stuck);
    assert!(delete_native_clipboard_history(&paths).expect("the next run finishes"));
    assert_eq!(existing(&paths, NEW_ID, &HISTORY), Vec::<&str>::new());
}
