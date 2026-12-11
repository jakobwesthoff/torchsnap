// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::Path;

use super::*;

const HELPER: &str = "torchsnap-helper-echo";

/// Creates `relative` below `root` as an empty file, with its directories.
fn touch(root: &Path, relative: &str) -> PathBuf {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("a file below the root"))
        .expect("create the directories");
    std::fs::write(&path, b"").expect("create the file");
    path
}

#[test]
fn a_helper_next_to_the_app_in_the_bundle_is_found() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = touch(root.path(), "Torchsnap.app/Contents/MacOS/torchsnap");
    let helper = touch(
        root.path(),
        "Torchsnap.app/Contents/MacOS/torchsnap-helper-echo",
    );

    assert_eq!(locate(&app, HELPER), Some(helper));
}

#[test]
fn a_helper_next_to_the_app_in_the_bin_directory_of_an_install_is_found() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = touch(root.path(), "usr/bin/torchsnap");
    let helper = touch(root.path(), "usr/bin/torchsnap-helper-echo");

    assert_eq!(locate(&app, HELPER), Some(helper));
}

#[test]
fn a_helper_next_to_the_binary_in_a_build_is_found() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = touch(root.path(), "target/debug/torchsnap");
    let helper = touch(root.path(), "target/debug/torchsnap-helper-echo");

    assert_eq!(locate(&app, HELPER), Some(helper));
}

#[test]
fn an_example_finds_the_helper_one_directory_up() {
    let root = tempfile::tempdir().expect("tempdir");
    let example = touch(root.path(), "target/release/examples/headless");
    let helper = touch(root.path(), "target/release/torchsnap-helper-echo");

    assert_eq!(locate(&example, HELPER), Some(helper));
}

#[test]
fn a_missing_helper_is_not_found() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = touch(root.path(), "target/debug/torchsnap");

    assert_eq!(locate(&app, HELPER), None);
}

/// A directory of the helper's name is no executable.
#[test]
fn a_directory_of_the_helpers_name_is_not_found() {
    let root = tempfile::tempdir().expect("tempdir");
    let app = touch(root.path(), "target/debug/torchsnap");
    std::fs::create_dir(root.path().join("target/debug/torchsnap-helper-echo"))
        .expect("a directory");

    assert_eq!(locate(&app, HELPER), None);
}

/// Test executables live in `target/<profile>/deps/`. They start their
/// helpers through `Program::test_binary` or a path cargo gives them, so
/// the lookup has no branch for them.
#[test]
fn a_test_executable_in_deps_does_not_find_the_helper_one_directory_up() {
    let root = tempfile::tempdir().expect("tempdir");
    let test = touch(root.path(), "target/debug/deps/torchsnap_app-0123");
    touch(root.path(), "target/debug/torchsnap-helper-echo");

    assert_eq!(locate(&test, HELPER), None);
}

struct Echo;

impl Helper for Echo {
    const NAME: &'static str = "echo";
    const PROTOCOL: u32 = 1;
    type Identity = String;
    type Request = String;
    type Answer = String;
}

#[test]
fn the_executable_is_named_after_the_kind() {
    assert_eq!(
        executable_name::<Echo>(),
        format!("torchsnap-helper-echo{}", std::env::consts::EXE_SUFFIX)
    );
}

#[test]
fn a_test_binary_runs_only_its_entry_test_and_marks_it() {
    let program = Program::test_binary("helper::tests::entry", &[("EXTRA", "value")]);

    assert_eq!(
        program.path,
        std::env::current_exe().expect("the test binary")
    );
    assert_eq!(
        program.args,
        [
            "helper::tests::entry",
            "--exact",
            "--nocapture",
            "--test-threads=1"
        ]
    );
    let names: Vec<_> = program.env.iter().map(|(name, _)| name.clone()).collect();
    assert!(names.contains(&OsString::from(crate::helper::serve::TEST_ENTRY_VARIABLE)));
    assert!(
        program
            .env
            .contains(&(OsString::from("EXTRA"), OsString::from("value")))
    );
}

/// A coverage run sets the variable; the helper's counts go to the same
/// profile files.
#[test]
fn a_test_binary_passes_the_coverage_profile_on_when_it_is_set() {
    let program = Program::test_binary("helper::tests::entry", &[]);

    let passed = program
        .env
        .iter()
        .find(|(name, _)| name == "LLVM_PROFILE_FILE")
        .map(|(_, value)| value.clone());
    assert_eq!(passed, std::env::var_os("LLVM_PROFILE_FILE"));
}
