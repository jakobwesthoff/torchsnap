// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("the directory reads")
        .map(|entry| {
            entry
                .expect("an entry reads")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_file_is_copied_with_its_content_and_its_length_is_returned() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let from = tmp.path().join("words.txt");
    std::fs::write(&from, b"Haus :: house").expect("write");
    let to = tmp.path().join("data").join("files").join("data-file");

    let length = copy_atomically(&from, &to).expect("the copy works");

    assert_eq!(length, 13);
    assert_eq!(std::fs::read(&to).expect("read"), b"Haus :: house");
    assert_eq!(std::fs::read(&from).expect("read"), b"Haus :: house");
}

#[test]
fn an_existing_copy_is_replaced_and_no_partial_file_stays() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let from = tmp.path().join("new.txt");
    std::fs::write(&from, b"new").expect("write");
    let to = tmp.path().join("files").join("data-file");
    std::fs::create_dir_all(to.parent().expect("a parent")).expect("mkdir");
    std::fs::write(&to, b"old content").expect("write");

    copy_atomically(&from, &to).expect("the copy works");

    assert_eq!(std::fs::read(&to).expect("read"), b"new");
    assert_eq!(names_in(to.parent().expect("a parent")), ["data-file"]);
}

#[test]
fn a_copy_that_fails_keeps_the_old_copy_and_leaves_nothing_behind() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let to = tmp.path().join("files").join("data-file");
    std::fs::create_dir_all(to.parent().expect("a parent")).expect("mkdir");
    std::fs::write(&to, b"old content").expect("write");

    let missing = copy_atomically(&tmp.path().join("gone.txt"), &to);
    let directory = copy_atomically(tmp.path(), &to);

    assert_eq!(
        missing.expect_err("no such file").kind(),
        io::ErrorKind::NotFound
    );
    assert!(directory.is_err(), "a directory is no file to copy");
    assert_eq!(std::fs::read(&to).expect("read"), b"old content");
    assert_eq!(names_in(to.parent().expect("a parent")), ["data-file"]);
}

#[test]
fn a_target_without_a_file_name_is_refused() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let from = tmp.path().join("words.txt");
    std::fs::write(&from, b"x").expect("write");

    let error = copy_atomically(&from, Path::new("/")).expect_err("no name");

    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn removing_a_copy_deletes_it_and_a_missing_one_is_fine() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let copy = tmp.path().join("data-file");
    std::fs::write(&copy, b"x").expect("write");

    remove_copy(&copy).expect("removes");
    assert!(!copy.exists());
    remove_copy(&copy).expect("a missing file is deleted already");
}

#[test]
fn a_copy_that_cannot_be_removed_reports_why() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let directory = tmp.path().join("folder");
    std::fs::create_dir(&directory).expect("mkdir");

    assert!(remove_copy(&directory).is_err(), "a directory is no copy");
}
