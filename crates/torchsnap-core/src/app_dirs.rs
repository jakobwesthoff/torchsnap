// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Application directories
//
// The directories a host without Tauri's path resolver hands to
// `HostServices`. They resolve exactly as Tauri's resolver does for
// the same bundle identifier, so a build without Tauri finds the
// profile of the Tauri build: `settings.json`, the databases, user
// gadgets and the control socket.
// =========================================================

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

/// Names a throw-away profile directory. With it set, every directory
/// the app writes to lies inside it, and the single-instance and control
/// sockets move to a short directory below the user's temporary directory
/// (see `torchsnap-platform`).
pub const PROFILE_DIR_ENV: &str = "TORCHSNAP_PROFILE_DIR";

/// Marks an instance driven by a test harness. It switches the control
/// channel on, so it is only accepted together with [`PROFILE_DIR_ENV`].
pub const TEST_INSTANCE_ENV: &str = "TORCHSNAP_TEST_INSTANCE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home_dir: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// `<data_dir>/<identifier>`.
    pub app_data_dir: PathBuf,
    /// `<cache dir>/<identifier>`.
    pub app_cache_dir: PathBuf,
    /// Where the log file lives: `~/Library/Logs/Torchsnap`, which
    /// Console.app lists. Inside the profile for a throw-away profile.
    pub log_dir: PathBuf,
}

impl AppDirs {
    /// The platform's directories for the app named by the bundle
    /// `identifier` (`app.torchsnap`), or the profile named by
    /// [`PROFILE_DIR_ENV`].
    pub fn resolve(identifier: &str) -> anyhow::Result<Self> {
        let profile = std::env::var_os(PROFILE_DIR_ENV);
        Self::resolve_in(identifier, profile.as_deref().map(Path::new))
    }

    /// As [`AppDirs::resolve`], with the profile given instead of read
    /// from the environment.
    ///
    /// The home directory stays the real one: it is where the user's
    /// applications are looked up, not something the app writes to. A
    /// relative or empty profile is refused, since it would depend on the
    /// working directory the process happens to start in.
    pub fn resolve_in(identifier: &str, profile: Option<&Path>) -> anyhow::Result<Self> {
        let home_dir = dirs::home_dir().context("resolve the home directory")?;
        if let Some(profile) = profile {
            if !profile.is_absolute() {
                bail!(
                    "{PROFILE_DIR_ENV} must be an absolute path, got {}",
                    profile.display()
                );
            }
            return Ok(Self {
                home_dir,
                config_dir: profile.join("config"),
                data_dir: profile.join("data"),
                app_data_dir: profile.join("data").join(identifier),
                app_cache_dir: profile.join("cache").join(identifier),
                log_dir: profile.join("logs"),
            });
        }
        let cache_dir = dirs::cache_dir().context("resolve the cache directory")?;
        let data_dir = dirs::data_dir().context("resolve the data directory")?;
        Ok(Self {
            log_dir: home_dir.join("Library/Logs/Torchsnap"),
            home_dir,
            config_dir: dirs::config_dir().context("resolve the config directory")?,
            app_data_dir: data_dir.join(identifier),
            app_cache_dir: cache_dir.join(identifier),
            data_dir,
        })
    }
}

/// [`test_instance`] for the process's own environment.
pub fn test_instance_from_env() -> anyhow::Result<bool> {
    let profile = std::env::var_os(PROFILE_DIR_ENV).map(PathBuf::from);
    test_instance(
        profile.as_deref(),
        std::env::var_os(TEST_INSTANCE_ENV).as_deref(),
    )
}

/// Whether the process is a test instance: `flag` is the value of
/// [`TEST_INSTANCE_ENV`]. An instance that is not on a throw-away
/// `profile` is refused, because a test instance switches on a control
/// channel that can drive the user's own launcher.
pub fn test_instance(profile: Option<&Path>, flag: Option<&OsStr>) -> anyhow::Result<bool> {
    let Some(flag) = flag.filter(|flag| !flag.is_empty()) else {
        return Ok(false);
    };
    if profile.is_none() {
        bail!("{TEST_INSTANCE_ENV} is set ({flag:?}) without {PROFILE_DIR_ENV}");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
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
}
