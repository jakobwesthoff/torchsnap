// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::*;

#[test]
fn test_executables_of_one_profile_share_a_directory_in_both_layouts_of_cargo() {
    for executable in [
        "/work/target/debug/deps/runtime-1a2b",
        "/work/target/debug/build/runtime/1a2b/out/runtime-1a2b",
        "/work/target/debug/build/app/3c4d/out/app-3c4d",
        // A checkout below a directory with one of the two names.
        "/home/build/work/target/debug/deps/runtime-1a2b",
    ] {
        let directory = profile_directory(Path::new(executable)).expect("a profile directory");
        assert!(directory.ends_with("work/target/debug"), "{directory:?}");
    }
}

#[test]
fn an_executable_outside_a_build_has_no_profile_directory() {
    assert_eq!(profile_directory(Path::new("/usr/bin/runtime")), None);
}

/// The lock belongs to an open file, so a second handle in this process
/// meets it as another process would.
#[test]
fn a_directory_is_locked_against_other_processes_while_it_is_warmed() {
    let try_lock = |dir: &Path| {
        File::open(dir.join(LOCK_FILE))
            .expect("the lock file is there")
            .try_lock()
    };
    let mut warmed = false;

    let dir = dir_for(b"a_directory_is_locked_while_it_is_warmed", |dir| {
        warmed = true;
        assert!(
            matches!(try_lock(dir), Err(std::fs::TryLockError::WouldBlock)),
            "another process could warm the directory at once"
        );
    });

    assert!(warmed);
    try_lock(&dir).expect("the lock is free once the directory is warm");
}
