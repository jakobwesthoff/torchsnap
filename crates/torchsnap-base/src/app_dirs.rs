// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Application directories
//
// Where the app keeps its files, as one value. On macOS the data and cache
// directories are the ones releases up to 0.16 used, Tauri's directories for
// the bundle identifier, so their profile is found: `settings.json`, the
// databases and user gadgets. On Linux every directory is the XDG one the
// `dirs` crate names.
// =========================================================

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use torchsnap_gadget_manifest::GadgetId;

use crate::paths::PlatformPaths;

/// Names a throw-away profile directory. With it set, every directory
/// the app writes to lies inside it, the single-instance and control
/// sockets in its `run` directory (see `torchsnap-platform`).
pub const PROFILE_DIR_ENV: &str = "TORCHSNAP_PROFILE_DIR";

/// Marks an instance driven by a test harness. It switches the control
/// channel on, so it is only accepted together with [`PROFILE_DIR_ENV`].
pub const TEST_INSTANCE_ENV: &str = "TORCHSNAP_TEST_INSTANCE";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    pub home_dir: PathBuf,
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    /// `<config_dir>/<identifier>`, where `settings.json` lives. On macOS
    /// the config and data directories are both Application Support, so
    /// this is the same directory as `app_data_dir`.
    pub app_config_dir: PathBuf,
    /// `<data_dir>/<identifier>`.
    pub app_data_dir: PathBuf,
    /// `<cache dir>/<identifier>`.
    pub app_cache_dir: PathBuf,
    /// Where the log file lives: `~/Library/Logs/Torchsnap` on macOS,
    /// which Console.app lists, and `<state dir>/<identifier>` elsewhere
    /// (`~/.local/state/app.torchsnap` by default on Linux). Inside the
    /// profile for a throw-away profile.
    pub log_dir: PathBuf,
}

impl AppDirs {
    /// The directories of these that a gadget's permission rules can name.
    pub fn platform_paths(&self) -> PlatformPaths {
        PlatformPaths {
            home: self.home_dir.clone(),
            xdg_config: self.config_dir.clone(),
            xdg_data: self.data_dir.clone(),
        }
    }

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
                app_config_dir: profile.join("config").join(identifier),
                app_data_dir: profile.join("data").join(identifier),
                app_cache_dir: profile.join("cache").join(identifier),
                log_dir: profile.join("logs"),
            });
        }
        let cache_dir = dirs::cache_dir().context("resolve the cache directory")?;
        let data_dir = dirs::data_dir().context("resolve the data directory")?;
        // `dirs` has no log directory. A system without a state directory
        // (Windows) fails here; it is not a target of the app.
        let log_dir = if cfg!(target_os = "macos") {
            home_dir.join("Library/Logs/Torchsnap")
        } else {
            dirs::state_dir()
                .context("resolve the state directory")?
                .join(identifier)
        };
        let config_dir = dirs::config_dir().context("resolve the config directory")?;
        Ok(Self {
            log_dir,
            home_dir,
            app_config_dir: config_dir.join(identifier),
            config_dir,
            app_data_dir: data_dir.join(identifier),
            app_cache_dir: cache_dir.join(identifier),
            data_dir,
        })
    }

    /// The directories that hold Torchsnap's own files: the app data
    /// directory (the databases, every gadget's data and the installed
    /// packages), the app config directory with `settings.json`, the
    /// cache directory and the log directory. The config directory is
    /// listed only where it is a directory of its own: on macOS it is the
    /// data directory. `config_dir` and `data_dir` are not among them:
    /// they are the system's roots that every app shares.
    pub fn own_dirs(&self) -> Vec<OwnDir> {
        let mut own = vec![OwnDir::Data(self.app_data_dir.clone())];
        if self.app_config_dir != self.app_data_dir {
            own.push(OwnDir::Config(self.app_config_dir.clone()));
        }
        own.push(OwnDir::Cache(self.app_cache_dir.clone()));
        own.push(OwnDir::Logs(self.log_dir.clone()));
        own
    }
}

/// One directory of Torchsnap's own files, named by what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnDir {
    Data(PathBuf),
    Config(PathBuf),
    Cache(PathBuf),
    Logs(PathBuf),
}

impl OwnDir {
    pub fn path(&self) -> &Path {
        match self {
            Self::Data(path) | Self::Config(path) | Self::Cache(path) | Self::Logs(path) => path,
        }
    }
}

/// Where the compiled files of `gadget_id` live:
/// `<app cache dir>/compile-cache/<id>`. They are rebuilt from the
/// gadget's WASM when missing, so they belong in the cache directory. The
/// gadget loader writes them and the start that finishes an uninstall
/// removes them.
pub fn compile_cache_dir(app_cache_dir: &Path, gadget_id: &GadgetId) -> PathBuf {
    app_cache_dir.join("compile-cache").join(gadget_id.as_str())
}

/// The icon cache, `<app cache dir>/icons`, with a folder for each gadget
/// whose icons it holds.
pub fn icon_cache_dir(app_cache_dir: &Path) -> PathBuf {
    app_cache_dir.join("icons")
}

/// The state tree of `gadget_id`, `<app data dir>/gadget-home/<id>/`.
/// An uninstall removes it, and a renamed gadget keeps it under its new
/// id.
pub fn gadget_home_dir(app_data_dir: &Path, gadget_id: &GadgetId) -> PathBuf {
    app_data_dir.join("gadget-home").join(gadget_id.as_str())
}

/// The database of a gadget's SQL storage,
/// `sql/storage.sqlite3` in its [`gadget_home_dir`].
pub fn gadget_database_path(app_data_dir: &Path, gadget_id: &GadgetId) -> PathBuf {
    gadget_home_dir(app_data_dir, gadget_id)
        .join("sql")
        .join("storage.sqlite3")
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
#[path = "app_dirs_tests.rs"]
mod tests;
