// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core's app and settings discovery traits over the platform.
//!
//! Core's app launcher and system settings gadgets list what these
//! find; the platform crate does the finding and draws the icons.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use image::DynamicImage;
use torchsnap_builtin_gadgets::platform::app_discovery::{self as core_apps, AppDiscoveryError};
use torchsnap_builtin_gadgets::platform::settings_discovery::{
    self as core_panes, SettingsDiscoveryError,
};
use torchsnap_platform::{AppDiscovery, Icons, SettingsDiscovery};

/// The side in pixels icons are drawn at: the size core's icon cache
/// stores them at (`TARGET_SIZE` in `icons/icon_processing.rs`).
const ICON_SIZE: u32 = 256;

/// The installed applications, for core's app launcher gadget.
pub struct PlatformApps {
    apps: Arc<dyn AppDiscovery>,
    icons: Arc<dyn Icons>,
}

impl PlatformApps {
    pub fn new(apps: Arc<dyn AppDiscovery>, icons: Arc<dyn Icons>) -> Self {
        Self { apps, icons }
    }
}

impl core_apps::AppDiscovery for PlatformApps {
    fn discover(&self) -> Result<Vec<core_apps::DiscoveredApp>, AppDiscoveryError> {
        let apps = self
            .apps
            .applications()
            .map_err(|error| AppDiscoveryError::Scan(error.into()))?;
        // The bundle path is the app's id on macOS: two copies of one
        // app are two entries.
        Ok(apps
            .into_iter()
            .map(|app| core_apps::DiscoveredApp {
                id: app.path.to_string_lossy().into_owned(),
                name: app.name,
                path: app.path,
                bundle_id: app.bundle_id,
                icon_path: None,
            })
            .collect())
    }

    fn icon(
        &self,
        app: &core_apps::DiscoveredApp,
    ) -> Result<Option<DynamicImage>, AppDiscoveryError> {
        file_icon(self.icons.as_ref(), &app.path)
            .map(Some)
            .map_err(|error| AppDiscoveryError::Icon(error.into()))
    }
}

/// The panes of System Settings, for core's system settings gadget.
pub struct PlatformPanes {
    panes: Arc<dyn SettingsDiscovery>,
    icons: Arc<dyn Icons>,
    /// The URL of each pane the last successful `discover` found, by
    /// id. The gadget opens only panes it listed, so a pane is always
    /// discovered before it is opened.
    urls: Mutex<HashMap<String, String>>,
}

impl PlatformPanes {
    pub fn new(panes: Arc<dyn SettingsDiscovery>, icons: Arc<dyn Icons>) -> Self {
        Self {
            panes,
            icons,
            urls: Mutex::new(HashMap::new()),
        }
    }
}

impl core_panes::SettingsDiscovery for PlatformPanes {
    fn discover(&self) -> Result<Vec<core_panes::SettingsPane>, SettingsDiscoveryError> {
        let panes = self
            .panes
            .panes()
            .map_err(|error| SettingsDiscoveryError::Scan(error.into()))?;
        *self.urls.lock().expect("pane URL map not poisoned") = panes
            .iter()
            .map(|pane| (pane.id.clone(), pane.url.clone()))
            .collect();
        Ok(panes
            .into_iter()
            .map(|pane| core_panes::SettingsPane {
                id: pane.id,
                name: pane.name,
                icon_source: pane.bundle,
                icon_path: None,
            })
            .collect())
    }

    fn icon(&self, source: &Path) -> Result<Option<DynamicImage>, SettingsDiscoveryError> {
        file_icon(self.icons.as_ref(), source)
            .map(Some)
            .map_err(|error| SettingsDiscoveryError::Icon(error.into()))
    }

    fn pane_url(&self, pane_id: &str) -> Result<String, SettingsDiscoveryError> {
        self.urls
            .lock()
            .expect("pane URL map not poisoned")
            .get(pane_id)
            .cloned()
            .ok_or_else(|| {
                SettingsDiscoveryError::PaneUrl(
                    format!("no settings pane `{pane_id}` was discovered").into(),
                )
            })
    }
}

/// The icon Finder shows for `path`, decoded for core's icon cache.
pub(super) fn file_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<DynamicImage> {
    let png = icons
        .file_icon_png(path, ICON_SIZE)
        .with_context(|| format!("draw the icon of {}", path.display()))?;
    image::load_from_memory(&png).with_context(|| format!("decode the icon of {}", path.display()))
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
