// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Installed Applications
//
// Discovering the installed applications, drawing their icons and
// launching them. The embedding application implements it over the
// platform crate, which holds how each system does it.
// =========================================================

use std::path::PathBuf;

use torchsnap_base::error::Cause;
use torchsnap_gadget_services::host_api::host::OpenLimit;

use super::icon::SystemIcon;

/// Why an application scan, an icon or a launch failed.
#[derive(Debug, thiserror::Error)]
pub enum InstalledAppsError {
    #[error("list the installed applications")]
    Scan(#[source] Cause),
    #[error("draw an application icon")]
    Icon(#[source] Cause),
    #[error("launch an application")]
    Launch(#[source] Cause),
}

/// A single discovered application on the system.
#[derive(Clone)]
pub struct DiscoveredApp {
    /// Unique identifier for this application, which `launch` takes.
    /// On macOS this is the absolute path to the `.app` bundle; on
    /// Linux the desktop file ID, such as `org.gnome.Nautilus.desktop`.
    pub id: String,

    /// User-facing display name (e.g., "Safari", "Visual Studio Code").
    pub name: String,

    /// Filesystem path to the application: the bundle on macOS, the
    /// `.desktop` file on Linux. Used as subtitle in the result list and
    /// for revealing.
    pub path: PathBuf,

    /// Platform-specific application identifier (e.g., macOS
    /// `CFBundleIdentifier` like `"com.apple.Safari"`). Used as part
    /// of the icon cache key. `None` on platforms that don't have
    /// bundle identifiers.
    pub bundle_id: Option<String>,

    /// Further texts a search finds the app by, besides its name, such
    /// as its English name in a German session.
    pub keywords: Vec<String>,

    /// The `AssetIcon` text of the app's icon: the cached icon file, or
    /// a template icon's URL. Populated during gadget setup; `None`
    /// until then or if icon extraction failed.
    pub icon_path: Option<String>,
}

/// Discovers and manages installed applications on the current
/// platform.
///
/// Implementations must be `Send + Sync` because discovery and
/// icon extraction run on background threads during gadget setup
/// and cache refresh.
pub trait InstalledApps: Send + Sync {
    /// Scan the system for installed applications a user can launch.
    ///
    /// An app the user starts on purpose is included even when it shows
    /// no window of its own, such as a menu-bar app. A part of another
    /// application that the user does not start, such as a login item
    /// or a helper process, is left out.
    ///
    /// The caller replaces its app list and deletes the icons of apps
    /// no longer listed when this returns `Ok`, and keeps both on
    /// `Err`. An implementation whose backend can answer with nothing
    /// when it fails returns `Err` for a list without any app.
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError>;

    /// The icon of an application. Returns `Ok(None)` if the platform
    /// has no icons, or `Err` on failure.
    fn icon(&self, app: &DiscoveredApp) -> Result<Option<SystemIcon>, InstalledAppsError>;

    /// Starts the application `app_id` from the last `discover`. Returns
    /// once the system took it on, or fails at `limit`. An id the last
    /// discovery did not list fails.
    fn launch(&self, app_id: &str, limit: &OpenLimit) -> Result<(), InstalledAppsError>;

    /// The icon theme `icon` draws from now, if icons have one. The
    /// gadget keys its cached icons by it, so a theme change draws them
    /// again.
    fn icon_theme(&self) -> Option<String> {
        None
    }
}
