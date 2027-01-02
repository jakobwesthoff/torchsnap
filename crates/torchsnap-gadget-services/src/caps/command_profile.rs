// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// CommandProfile
//
// What running a gadget's program differs in per system. The app builds
// one profile at start and hands it to every `CommandCap`, so the code
// that spawns has no per-system branches and a test builds either
// profile on any machine.
// =========================================================

use std::path::{Path, PathBuf};

/// The system-specific values of running a gadget's program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandProfile {
    /// The child's `PATH`, which a bare `binary` name is looked up on.
    pub search_path: String,
    /// Where each call's `cwd/`, `home/` and `tmp/` are created.
    pub spawn_base: PathBuf,
    /// Keys of the host's environment whose values pass to the child, in
    /// addition to the `LC_*` locale keys every system passes.
    pub inherited_keys: &'static [&'static str],
}

impl CommandProfile {
    /// The system directories plus the Homebrew prefixes of Intel
    /// (`/usr/local/bin`) and Apple silicon (`/opt/homebrew/bin`) Macs,
    /// where the command-line tools gadgets run are usually installed.
    const MACOS_SEARCH_PATH: &'static str =
        "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin:/opt/homebrew/bin";

    /// CoreFoundation reads the default text encoding from
    /// `__CF_USER_TEXT_ENCODING`.
    const MACOS_INHERITED_KEYS: &'static [&'static str] =
        &["LANG", "LANGUAGE", "TZ", "__CF_USER_TEXT_ENCODING"];

    /// The profile of macOS. `temp_dir` is the per-user temporary
    /// directory, below `/var/folders/`, so no other user can write an
    /// ancestor of a spawn directory.
    pub fn macos(temp_dir: PathBuf) -> Self {
        Self {
            search_path: Self::MACOS_SEARCH_PATH.to_owned(),
            spawn_base: temp_dir,
            inherited_keys: Self::MACOS_INHERITED_KEYS,
        }
    }

    /// The system folders, the folders of Snap and Flatpak and the prefix of
    /// Linuxbrew.
    const LINUX_SYSTEM_SEARCH_PATH: &'static str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin:/snap/bin:/var/lib/flatpak/exports/bin:/home/linuxbrew/.linuxbrew/bin";

    /// Folders below the home folder, last on the path.
    const LINUX_HOME_SEARCH_DIRECTORIES: [&'static str; 2] =
        [".local/bin", ".local/share/flatpak/exports/bin"];

    /// The session keys let `notify-send`, `gdbus` and `wl-copy` reach the
    /// user's desktop.
    const LINUX_INHERITED_KEYS: &'static [&'static str] = &[
        "LANG",
        "LANGUAGE",
        "TZ",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
    ];

    /// The profile of Linux. `run_dir` is the run directory of the app,
    /// private to the user (ADR 153), so no other user can write an
    /// ancestor of a spawn directory. `home` is the user's home folder,
    /// which the user-owned folders of the search path lie below.
    pub fn linux(run_dir: PathBuf, home: &Path) -> Self {
        let home_directories = Self::LINUX_HOME_SEARCH_DIRECTORIES
            .iter()
            .map(|directory| home.join(directory).to_string_lossy().into_owned());
        let search_path = std::iter::once(Self::LINUX_SYSTEM_SEARCH_PATH.to_owned())
            .chain(home_directories)
            .collect::<Vec<_>>()
            .join(":");
        Self {
            search_path,
            spawn_base: run_dir,
            inherited_keys: Self::LINUX_INHERITED_KEYS,
        }
    }

    /// Whether the host's value of `key` passes to the child.
    pub(super) fn inherits(&self, key: &std::ffi::OsStr) -> bool {
        let Some(key) = key.to_str() else {
            return false;
        };
        self.inherited_keys.contains(&key) || key.starts_with("LC_")
    }
}

#[cfg(test)]
#[path = "command_profile_tests.rs"]
mod tests;
