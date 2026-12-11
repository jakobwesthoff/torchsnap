// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings Discovery
//
// Platform-abstracted trait for discovering system settings
// panes. The embedding application implements it; the GPUI app
// does so over the platform crate (ExtensionKit `.appex` bundles
// on macOS, the settings panels' `.desktop` files on Linux).
//
// Besides listing panes, an implementation opens one (`open`) and
// renders its icon from the file every pane names as its
// `icon_source`.
// =========================================================

use std::path::{Path, PathBuf};

use torchsnap_base::error::Cause;
use torchsnap_gadget_services::host_api::host::OpenLimit;

use super::icon::SystemIcon;

/// Why a settings pane scan, an icon or an open failed.
#[derive(Debug, thiserror::Error)]
pub enum SettingsDiscoveryError {
    #[error("list the settings panes")]
    Scan(#[source] Cause),
    #[error("draw a settings pane icon")]
    Icon(#[source] Cause),
    #[error("open a settings pane")]
    Open(#[source] Cause),
}

/// A single discovered system settings pane.
#[derive(Clone)]
pub struct SettingsPane {
    /// Platform-specific identifier used to open this pane.
    /// macOS: `CFBundleIdentifier` (e.g., `"com.apple.Network-Settings.extension"`).
    /// Linux: the desktop file ID (e.g., `"gnome-display-panel.desktop"`).
    pub id: String,

    /// User-facing display name, localized to the system language.
    pub name: String,

    /// Further texts a search finds the pane by, besides its name, such
    /// as its English name in a German session.
    pub keywords: Vec<String>,

    /// The file the pane's icon is drawn from (the `.appex` bundle on
    /// macOS, the `.desktop` file on Linux). The gadget hands it back to
    /// `SettingsDiscovery::icon`.
    pub icon_source: PathBuf,

    /// The `AssetIcon` text of the pane's icon: the cached icon file, or
    /// a template icon's URL. Populated during gadget setup; `None` until
    /// then or if icon extraction failed.
    pub icon_path: Option<String>,
}

/// Discovers and manages system settings panes on the current
/// platform.
///
/// Implementations must be `Send + Sync` because discovery runs
/// on a background thread during gadget setup.
pub trait SettingsDiscovery: Send + Sync {
    /// Scan the system for available settings panes.
    ///
    /// Returns the list of panes that can be opened by the user.
    /// Platform-specific filtering (e.g., requiring URL scheme
    /// support on macOS) is handled by the implementation.
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError>;

    /// The icon of a settings pane, from the `icon_source` that
    /// `discover` stored on the pane. Returns `Ok(None)` if no icon is
    /// available.
    fn icon(&self, source: &Path) -> Result<Option<SystemIcon>, SettingsDiscoveryError>;

    /// The icon theme `icon` draws from now, if icons have one. The
    /// gadget keys its cached icons by it, so a theme change draws them
    /// again.
    fn icon_theme(&self) -> Option<String> {
        None
    }

    /// Shows the pane with this id (`SettingsPane::id`) in the system
    /// settings. Returns once the system took it on, or fails at
    /// `limit`. Fails where the platform cannot open settings panes.
    fn open(&self, pane_id: &str, limit: &OpenLimit) -> Result<(), SettingsDiscoveryError>;
}
