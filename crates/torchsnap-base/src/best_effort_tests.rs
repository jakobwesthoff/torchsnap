// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;
use torchsnap_test_support::log_capture::capture;

#[test]
fn a_missing_leftover_is_the_goal_and_logs_nothing() {
    let dir = tempfile::tempdir().expect("create temp dir");

    let records = capture(|| remove_file(&dir.path().join("gone")));

    assert!(records.is_empty(), "{records:?}");
}

#[test]
fn a_leftover_that_cannot_be_removed_is_logged_with_the_cause() {
    let dir = tempfile::tempdir().expect("create temp dir");
    // A directory is no file, so removing it as one fails.
    let target = dir.path().join("is-a-directory");
    std::fs::create_dir(&target).expect("mkdir");

    let os_error = std::fs::remove_file(&target).expect_err("a directory is not a file");

    let records = capture(|| remove_file(&target));

    assert_eq!(records.len(), 1, "{records:?}");
    assert_eq!(
        records[0].message,
        format!("Could not remove {}: {os_error}", target.display())
    );
}

#[test]
fn a_removed_tree_is_gone() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let tree = dir.path().join("a");
    std::fs::create_dir_all(tree.join("b")).expect("mkdir");

    remove_dir_all(&tree);

    assert!(!tree.exists());
}
