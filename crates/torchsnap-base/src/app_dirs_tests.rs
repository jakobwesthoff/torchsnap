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
        &dirs.app_config_dir,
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
fn a_gadget_keeps_its_state_and_database_below_the_app_data_directory() {
    let data = Path::new("/tmp/data");
    let id = GadgetId::new("notes").expect("a valid id");

    assert_eq!(gadget_home_dir(data, &id), data.join("gadget-home/notes"));
    assert_eq!(
        gadget_database_path(data, &id),
        data.join("gadget-home/notes/sql/storage.sqlite3")
    );
}

#[test]
fn a_profile_keeps_the_settings_in_its_config_directory() {
    let profile = Path::new("/tmp/ts-profile");

    let dirs =
        AppDirs::resolve_in("app.torchsnap", Some(profile)).expect("a test machine has a home");

    assert_eq!(dirs.app_config_dir, profile.join("config/app.torchsnap"));
}

#[cfg(target_os = "macos")]
#[test]
fn on_macos_the_log_directory_is_the_one_console_app_lists() {
    let dirs = AppDirs::resolve_in("app.torchsnap", None).expect("a test machine has a home");

    assert_eq!(dirs.log_dir, dirs.home_dir.join("Library/Logs/Torchsnap"));
}

#[cfg(target_os = "linux")]
#[test]
fn on_linux_the_log_directory_is_below_the_xdg_state_directory() {
    let dirs = AppDirs::resolve_in("app.torchsnap", None).expect("a test machine has a home");

    assert_eq!(
        dirs.log_dir,
        dirs::state_dir()
            .expect("Linux has a state directory")
            .join("app.torchsnap")
    );
}

#[test]
fn without_an_override_the_directories_are_the_platforms() {
    assert_eq!(
        AppDirs::resolve_in("app.torchsnap", None).expect("a test machine has a home"),
        AppDirs::resolve("app.torchsnap").expect("a test machine has a home"),
    );
}

#[test]
fn a_gadget_keeps_its_compiled_code_in_the_app_cache_directory() {
    let app_cache_dir = Path::new("/home/ada/.cache/app.torchsnap");

    assert_eq!(
        compile_cache_dir(
            app_cache_dir,
            &torchsnap_gadget_manifest::test_support::gid("app-torchsnap-calculator")
        ),
        Path::new("/home/ada/.cache/app.torchsnap/compile-cache/app-torchsnap-calculator")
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

    assert_eq!(dirs.app_config_dir, dirs.config_dir.join("app.torchsnap"));
    assert_eq!(dirs.app_data_dir, dirs.data_dir.join("app.torchsnap"));
    assert_eq!(
        dirs.app_cache_dir
            .file_name()
            .and_then(|name| name.to_str()),
        Some("app.torchsnap")
    );
}

#[test]
fn the_own_dirs_are_the_app_data_config_cache_and_log_directories() {
    let dirs = AppDirs::resolve_in("app.torchsnap", Some(Path::new("/tmp/ts-profile")))
        .expect("a test machine has a home");

    assert_eq!(
        dirs.own_dirs(),
        vec![
            OwnDir::Data(dirs.app_data_dir.clone()),
            OwnDir::Config(dirs.app_config_dir.clone()),
            OwnDir::Cache(dirs.app_cache_dir.clone()),
            OwnDir::Logs(dirs.log_dir.clone()),
        ]
    );
}

#[test]
fn a_config_directory_that_is_the_data_directory_is_listed_once() {
    let mut dirs = AppDirs::resolve_in("app.torchsnap", Some(Path::new("/tmp/ts-profile")))
        .expect("a test machine has a home");
    dirs.app_config_dir = dirs.app_data_dir.clone();

    assert_eq!(
        dirs.own_dirs(),
        vec![
            OwnDir::Data(dirs.app_data_dir.clone()),
            OwnDir::Cache(dirs.app_cache_dir.clone()),
            OwnDir::Logs(dirs.log_dir.clone()),
        ]
    );
}

#[test]
fn the_shared_system_roots_are_not_own_dirs() {
    let dirs = AppDirs::resolve("app.torchsnap").expect("a test machine has a home");

    let own: Vec<PathBuf> = dirs
        .own_dirs()
        .iter()
        .map(|dir| dir.path().to_path_buf())
        .collect();
    for shared in [&dirs.home_dir, &dirs.config_dir, &dirs.data_dir] {
        assert!(
            !own.contains(shared),
            "{} is shared with other apps",
            shared.display()
        );
    }
}

#[test]
fn an_own_dir_hands_out_its_path_whatever_it_holds() {
    let path = Path::new("/tmp/own");

    for dir in [
        OwnDir::Data(path.into()),
        OwnDir::Config(path.into()),
        OwnDir::Cache(path.into()),
        OwnDir::Logs(path.into()),
    ] {
        assert_eq!(dir.path(), path);
    }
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
    assert_eq!(
        dirs.app_config_dir, dirs.app_data_dir,
        "settings.json stays the file earlier versions wrote"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn on_linux_the_settings_are_in_the_xdg_config_directory() {
    let dirs = AppDirs::resolve("app.torchsnap").expect("a test machine has a home");

    assert_eq!(
        dirs.app_config_dir,
        dirs::config_dir()
            .expect("Linux has a config directory")
            .join("app.torchsnap")
    );
    assert_ne!(dirs.app_config_dir, dirs.app_data_dir);
}

#[test]
fn the_platform_paths_are_the_home_config_and_data_directories() {
    let dirs = AppDirs::resolve_in("app.torchsnap", Some(Path::new("/tmp/ts-profile")))
        .expect("a test machine has a home");

    let paths = dirs.platform_paths();

    assert_eq!(paths.home, dirs.home_dir);
    assert_eq!(paths.xdg_config, dirs.config_dir);
    assert_eq!(paths.xdg_data, dirs.data_dir);
}
