// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use crate::linux::entries::fixture::Folders;

/// A lookup over the data folders `user` and `system`, in this order.
fn lookup(folders: &Folders) -> DesktopFileLookup {
    DesktopFileLookup::new(vec![
        folders.applications("user"),
        folders.applications("system"),
    ])
}

fn found(lookup: &DesktopFileLookup, identifier: &str) -> Option<PathBuf> {
    lookup
        .path_for_identifier(identifier)
        .expect("a lookup does not fail")
}

#[test]
fn a_desktop_file_id_is_found_in_a_later_folder() {
    let folders = Folders::new();
    let file = folders.write("system", "org.example.Notes.desktop", &[]);

    assert_eq!(
        found(&lookup(&folders), "org.example.Notes.desktop"),
        Some(file)
    );
}

#[test]
fn the_earlier_folder_wins() {
    let folders = Folders::new();
    folders.write("system", "org.example.Notes.desktop", &[]);
    let file = folders.write("user", "org.example.Notes.desktop", &[]);

    assert_eq!(
        found(&lookup(&folders), "org.example.Notes.desktop"),
        Some(file)
    );
}

#[test]
fn an_id_no_folder_holds_is_not_found() {
    let folders = Folders::new();
    folders.write("system", "org.example.Notes.desktop", &[]);

    assert_eq!(found(&lookup(&folders), "org.example.Mail.desktop"), None);
}

#[test]
fn only_a_plain_file_name_is_looked_up() {
    let folders = Folders::new();
    let file = folders.write("system", "org.example.Notes.desktop", &[]);
    folders.write("system", "vendor/tool.desktop", &[]);
    // A file beside the applications folder, which `..` would reach.
    std::fs::write(folders.root.path().join("system/outside.desktop"), "").expect("write the file");
    let lookup = lookup(&folders);

    let absolute = file.to_str().expect("a UTF-8 temp path");
    for identifier in [
        absolute,
        "../outside.desktop",
        "vendor/../org.example.Notes.desktop",
        "vendor/tool.desktop",
        "./org.example.Notes.desktop",
        "org.example.Notes.desktop/",
        "..",
        ".",
        "/",
        "",
    ] {
        assert_eq!(found(&lookup, identifier), None, "{identifier:?}");
    }
}
