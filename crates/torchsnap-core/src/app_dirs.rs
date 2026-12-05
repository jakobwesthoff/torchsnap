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

use std::path::PathBuf;

use anyhow::Context;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home_dir: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// `<data_dir>/<identifier>`.
    pub app_data_dir: PathBuf,
    /// `<cache dir>/<identifier>`.
    pub app_cache_dir: PathBuf,
}

impl AppDirs {
    /// The platform's directories for the app named by the bundle
    /// `identifier` (`app.torchsnap`).
    pub fn resolve(identifier: &str) -> anyhow::Result<Self> {
        let cache_dir = dirs::cache_dir().context("resolve the cache directory")?;
        let data_dir = dirs::data_dir().context("resolve the data directory")?;
        Ok(Self {
            home_dir: dirs::home_dir().context("resolve the home directory")?,
            config_dir: dirs::config_dir().context("resolve the config directory")?,
            app_data_dir: data_dir.join(identifier),
            app_cache_dir: cache_dir.join(identifier),
            data_dir,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
