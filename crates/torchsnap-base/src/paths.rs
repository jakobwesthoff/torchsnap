// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Path Resolution
//
// Runtime resolution of the `${...}` tokens in permission
// patterns. Two levels of resolution:
//
// - `PlatformPaths`: platform-level directories (home,
//   config, data). Resolved once at startup, shared across
//   all gadgets.
//
// - `GadgetPaths`: extends `PlatformPaths` with per-gadget
//   directories (gadget-data, gadget-archive). Built per
//   gadget during capability provisioning.
//
// Both implement the `PathResolver` trait of the manifest
// rules crate, which provides variable recognition,
// resolution, validation, and template substitution as a
// unified interface.
// =========================================================

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use torchsnap_gadget_manifest::vars::{
    ParseTimeResolver, PathResolver, ResolveError, VariableError, is_windows_drive_path,
};

// =========================================================
// PlatformPaths
// =========================================================

/// Platform-level directories shared across all gadgets.
/// Resolved once from the application handle at startup.
#[derive(Debug, Clone)]
pub struct PlatformPaths {
    pub home: PathBuf,
    pub xdg_config: PathBuf,
    pub xdg_data: PathBuf,
}

impl PathResolver for PlatformPaths {
    fn is_recognized(&self, name: &str) -> bool {
        matches!(name, "home" | "xdg-config" | "xdg-data")
    }

    fn resolve(&self, name: &str) -> Option<&Path> {
        match name {
            "home" => Some(&self.home),
            "xdg-config" => Some(&self.xdg_config),
            "xdg-data" => Some(&self.xdg_data),
            _ => None,
        }
    }
}

// =========================================================
// GadgetPaths
// =========================================================

/// Per-gadget path context extending `PlatformPaths` with
/// gadget-specific directories. Built by the gadget host
/// during capability provisioning.
#[derive(Debug, Clone)]
pub struct GadgetPaths {
    pub platform: Arc<PlatformPaths>,
    pub gadget_data: PathBuf,
    pub gadget_archive: PathBuf,
}

impl PathResolver for GadgetPaths {
    fn is_recognized(&self, name: &str) -> bool {
        matches!(name, "gadget-data" | "gadget-archive") || self.platform.is_recognized(name)
    }

    fn resolve(&self, name: &str) -> Option<&Path> {
        match name {
            "gadget-data" => Some(&self.gadget_data),
            "gadget-archive" => Some(&self.gadget_archive),
            _ => self.platform.resolve(name),
        }
    }
}
#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;

// =========================================================
// Patterns that belong to another operating system
// =========================================================

/// The operating system a review is shown on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    Linux,
    Windows,
}

impl Platform {
    /// The system this build runs on.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::MacOs
        }
    }
}

const MACOS_ONLY: [&str; 4] = [
    "/Library/",
    "/Applications/",
    "/System/",
    "${home}/Library/",
];
const LINUX_ONLY: [&str; 3] = ["/proc/", "/sys/", "/run/"];
/// Directories that exist on macOS and Linux and not on Windows. A grant
/// below them is live on macOS (`/etc` and `/var` are links into
/// `/private`), so the review lists it with the rest.
const UNIX_ONLY: [&str; 3] = ["/var/lib/", "/etc/", "/usr/share/"];

/// Whether a path pattern can only exist on another operating system.
///
/// The decision rests on the text of the pattern alone. A prefix is
/// foreign only where no such directory is expected. The install review
/// sets such a grant aside, and the filesystem capability grants nothing
/// for it, also where a directory of that name exists, such as a
/// `~/Library` a Linux user created.
pub fn is_for_other_system(pattern: &str, platform: Platform) -> bool {
    // A backslash is an ordinary character in a pattern on macOS and
    // Linux, so only a drive letter marks a Windows pattern.
    if is_windows_drive_path(pattern) {
        return platform != Platform::Windows;
    }
    if MACOS_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform != Platform::MacOs;
    }
    if LINUX_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform != Platform::Linux;
    }
    if UNIX_ONLY.iter().any(|prefix| pattern.starts_with(prefix)) {
        return platform == Platform::Windows;
    }
    false
}
