// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Application Discovery
//
// Platform-abstracted trait for discovering installed
// applications and extracting their icons.
//
// The embedding application implements it; the GPUI app does so
// over the platform crate (Spotlight, `Info.plist` and
// NSWorkspace icons on macOS), so the app launcher gadget itself
// stays fully platform-agnostic.
// =========================================================

use std::path::PathBuf;

use torchsnap_base::error::Cause;

use super::icon::SystemIcon;

/// Why an application scan or an icon failed.
#[derive(Debug, thiserror::Error)]
pub enum AppDiscoveryError {
    #[error("list the installed applications")]
    Scan(#[source] Cause),
    #[error("draw an application icon")]
    Icon(#[source] Cause),
}

/// A single discovered application on the system.
#[derive(Clone)]
pub struct DiscoveredApp {
    /// Unique identifier for this application. On macOS this is the
    /// absolute path to the `.app` bundle; other platforms use their
    /// own natural key (e.g., `.desktop` file path on Linux).
    pub id: String,

    /// User-facing display name (e.g., "Safari", "Visual Studio Code").
    pub name: String,

    /// Filesystem path to the application. Used as subtitle in the
    /// result list and for launching/revealing.
    pub path: PathBuf,

    /// Platform-specific application identifier (e.g., macOS
    /// `CFBundleIdentifier` like `"com.apple.Safari"`). Used as part
    /// of the icon cache key. `None` on platforms that don't have
    /// bundle identifiers.
    pub bundle_id: Option<String>,

    /// Absolute filesystem path to the cached icon file. Populated
    /// by `IconCache::ensure_icon()` during gadget setup; `None`
    /// until then or if icon extraction failed.
    pub icon_path: Option<String>,
}

/// Discovers and manages installed applications on the current
/// platform.
///
/// Implementations must be `Send + Sync` because discovery and
/// icon extraction run on background threads during gadget setup
/// and cache refresh.
pub trait AppDiscovery: Send + Sync {
    /// Scan the system for installed applications a user can launch.
    ///
    /// Apps without a Dock icon, such as menu-bar apps and background
    /// apps, are included, since users start them from the launcher on
    /// purpose.
    ///
    /// Implementations leave out bundles embedded in another
    /// application as its parts, such as login items or helper
    /// processes. An application shipped inside another one for users
    /// to open, which macOS keeps in a folder named `Applications`
    /// within it, is included.
    ///
    /// The caller replaces its app list and deletes the icons of apps
    /// no longer listed when this returns `Ok`, and keeps both on
    /// `Err`. An implementation whose backend can answer with nothing
    /// when it fails, such as Spotlight on macOS, returns `Err` for a
    /// list without any app.
    fn discover(&self) -> Result<Vec<DiscoveredApp>, AppDiscoveryError>;

    /// The icon of an application. Returns `Ok(None)` if the platform
    /// has no icons, or `Err` on failure.
    fn icon(&self, app: &DiscoveredApp) -> Result<Option<SystemIcon>, AppDiscoveryError>;

    /// The icon theme `icon` draws from now, if icons have one. The
    /// gadget keys its cached icons by it, so a theme change draws them
    /// again.
    fn icon_theme(&self) -> Option<String> {
        None
    }
}
