// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use super::pack_path;

/// nextest runs every test in a process of its own, and a static is never
/// dropped, so a pack in a fresh temporary directory per process stays in
/// the system's temporary directory forever, 39 MB a test. Beside the test
/// binary it is one file per binary, which the next process replaces.
#[test]
fn the_pack_is_built_beside_the_test_binary() {
    let binary = std::env::current_exe().expect("a test knows its binary");
    let deps = binary.parent().expect("a binary lies in a directory");
    assert_eq!(pack_path().parent(), Some(deps));
    assert!(pack_path().is_file());
}
