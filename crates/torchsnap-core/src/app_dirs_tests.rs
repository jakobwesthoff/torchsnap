// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::ffi::OsStr;

use super::*;

#[test]
fn a_profile_override_puts_every_app_directory_inside_the_profile() {
    let profile = Path::new("/tmp/ts-profile");

    let dirs =
        AppDirs::resolve_in("app.torchsnap", Some(profile)).expect("a test machine has a home");

    for dir in [
        &dirs.config_dir,
        &dirs.data_dir,
        &dirs.app_data_dir,
        &dirs.app_cache_dir,
        &dirs.log_dir,
    ] {
        assert!(
            dir.starts_with(profile),
            "{} leaves the profile",
            dir.display()
        );
    }
    assert_ne!(dirs.app_data_dir, dirs.app_cache_dir);
}

#[test]
fn the_log_directory_is_the_macos_one_without_an_override() {
    let dirs = AppDirs::resolve_in("app.torchsnap", None).expect("a test machine has a home");

    assert_eq!(dirs.log_dir, dirs.home_dir.join("Library/Logs/Torchsnap"));
}

#[test]
fn without_an_override_the_directories_are_the_platforms() {
    assert_eq!(
        AppDirs::resolve_in("app.torchsnap", None).expect("a test machine has a home"),
        AppDirs::resolve("app.torchsnap").expect("a test machine has a home"),
    );
}

#[test]
fn an_empty_profile_override_is_refused() {
    let error = AppDirs::resolve_in("app.torchsnap", Some(Path::new("")))
        .expect_err("an empty path would put the profile in the working directory");

    assert!(error.to_string().contains(PROFILE_DIR_ENV), "{error}");
}

#[test]
fn a_relative_profile_override_is_refused() {
    assert!(AppDirs::resolve_in("app.torchsnap", Some(Path::new("profile"))).is_err());
}

#[test]
fn a_test_instance_needs_a_profile_override() {
    let error = test_instance(None, Some(OsStr::new("1")))
        .expect_err("a test instance on the real profile would change the user's settings");

    assert!(error.to_string().contains(TEST_INSTANCE_ENV), "{error}");
}

#[test]
fn a_test_instance_on_a_profile_override_is_one() {
    let profile = Path::new("/tmp/ts-profile");

    assert!(test_instance(Some(profile), Some(OsStr::new("1"))).expect("allowed"));
}

#[test]
fn without_the_flag_or_with_an_empty_one_the_instance_is_a_normal_one() {
    let profile = Path::new("/tmp/ts-profile");

    assert!(!test_instance(Some(profile), None).expect("allowed"));
    assert!(!test_instance(Some(profile), Some(OsStr::new(""))).expect("allowed"));
    assert!(!test_instance(None, None).expect("allowed"));
}

#[test]
fn the_app_directories_sit_under_the_identifier() {
    let dirs = AppDirs::resolve("app.torchsnap").expect("a test machine has a home");

    assert_eq!(dirs.app_data_dir, dirs.data_dir.join("app.torchsnap"));
    assert_eq!(
        dirs.app_cache_dir
            .file_name()
            .and_then(|name| name.to_str()),
        Some("app.torchsnap")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn on_macos_the_data_dir_is_application_support() {
    let dirs = AppDirs::resolve("app.torchsnap").expect("a test machine has a home");

    assert_eq!(
        dirs.app_data_dir,
        dirs.home_dir
            .join("Library/Application Support/app.torchsnap")
    );
    assert_eq!(
        dirs.app_cache_dir,
        dirs.home_dir.join("Library/Caches/app.torchsnap")
    );
}
