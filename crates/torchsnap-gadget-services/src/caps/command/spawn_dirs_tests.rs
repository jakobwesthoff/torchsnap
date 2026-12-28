// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::super::test_support::*;
use super::super::*;
use super::*;

#[cfg(unix)]
#[test]
fn spawn_dirs_are_private_to_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let base = tempfile::TempDir::new().expect("tempdir");

    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");

    let root = dirs.cwd().parent().expect("cwd has a parent");
    for dir in [root, dirs.cwd()] {
        let mode = std::fs::metadata(dir)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700, "{}", dir.display());
    }
    assert!(
        root.file_name()
            .expect("root has a name")
            .to_string_lossy()
            .starts_with(SPAWN_DIR_PREFIX)
    );
}

#[test]
fn dropping_spawn_dirs_removes_them() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
    std::fs::write(dirs.cwd().join("file"), b"x").expect("write");

    drop(dirs);

    assert_eq!(entries(base.path()), Vec::<String>::new());
}

#[test]
fn dropping_spawn_dirs_that_are_already_gone_does_not_panic() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let dirs = SpawnDirs::create(base.path()).expect("spawn dirs");
    std::fs::remove_dir_all(dirs.cwd().parent().expect("root")).expect("remove");

    drop(dirs);

    assert_eq!(entries(base.path()), Vec::<String>::new());
}

#[test]
fn making_a_missing_tree_removable_is_a_no_op() {
    let base = tempfile::TempDir::new().expect("tempdir");
    make_tree_removable(&base.path().join("missing"));
}

#[test]
fn a_missing_spawn_base_fails_the_spawn() {
    let root = tempfile::TempDir::new().expect("tempdir");
    let cap = spawning_cap(root.path()).with_spawn_base(root.path().join("missing"));

    let result = cap.run("/bin/pwd", options(&[]));

    assert!(
        matches!(result, Err(CommandCapError::SpawnFailed { .. })),
        "{result:?}"
    );
}

#[test]
fn spawn_dirs_in_a_missing_base_fail_to_create() {
    let base = tempfile::TempDir::new().expect("tempdir");
    assert!(SpawnDirs::create(&base.path().join("missing")).is_err());
}

// ─── the child's environment ──────────────────────────

#[test]
fn stale_spawn_dirs_are_swept() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let stale = base.path().join(format!("{SPAWN_DIR_PREFIX}stale"));
    let fresh = base.path().join(format!("{SPAWN_DIR_PREFIX}fresh"));
    let unrelated = base.path().join("unrelated");
    for dir in [&stale, &fresh, &unrelated] {
        std::fs::create_dir_all(dir.join("home")).expect("dir");
    }
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for dir in [&stale, &unrelated] {
        std::fs::File::open(dir)
            .expect("open dir")
            .set_modified(two_hours_ago)
            .expect("set mtime");
    }

    sweep_stale_spawn_dirs(base.path(), std::time::Duration::from_secs(3600));

    let mut left = entries(base.path());
    left.sort();
    assert_eq!(
        left,
        vec![format!("{SPAWN_DIR_PREFIX}fresh"), "unrelated".to_string()]
    );
}

#[test]
fn sweeping_a_missing_base_does_nothing() {
    let base = tempfile::TempDir::new().expect("tempdir");
    sweep_stale_spawn_dirs(&base.path().join("missing"), std::time::Duration::ZERO);
}

#[cfg(unix)]
#[test]
fn sweeping_leaves_symlinks_alone() {
    let base = tempfile::TempDir::new().expect("tempdir");
    let target = tempfile::TempDir::new().expect("target");
    let link = base.path().join(format!("{SPAWN_DIR_PREFIX}link"));
    std::os::unix::fs::symlink(target.path(), &link).expect("link");

    sweep_stale_spawn_dirs(base.path(), std::time::Duration::ZERO);

    assert!(link.symlink_metadata().is_ok());
    assert!(target.path().exists());
}

// ─── the rule's cwd root ──────────────────────────────
