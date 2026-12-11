// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Core's app and settings discovery traits over the platform.
//!
//! Core's app launcher and system settings gadgets list what these
//! find; the platform crate does the finding and draws the icons.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use image::DynamicImage;
use torchsnap_builtin_gadgets::platform::icon::SystemIcon;
use torchsnap_builtin_gadgets::platform::installed_apps::{self as core_apps, InstalledAppsError};
use torchsnap_builtin_gadgets::platform::settings_discovery::{
    self as core_panes, SettingsDiscoveryError,
};
use torchsnap_gadget_services::host_api::host::OpenLimit as HostOpenLimit;
use torchsnap_platform::{AppDiscovery, AppLauncher, IconImage, Icons, SettingsDiscovery};

use super::host_services::platform_limit;

/// The side in pixels icons are drawn at: the size core's icon cache
/// stores them at (`TARGET_SIZE` in `icons/icon_processing.rs`).
const ICON_SIZE: u32 = 256;

/// The installed applications, for core's app launcher gadget.
pub struct PlatformApps {
    apps: Arc<dyn AppDiscovery>,
    launcher: Arc<dyn AppLauncher>,
    icons: Arc<dyn Icons>,
    /// The path of each app the last successful `discover` found, by id.
    /// The gadget launches only apps it listed, so an app is always
    /// discovered before it is launched.
    paths: Mutex<HashMap<String, PathBuf>>,
}

impl PlatformApps {
    pub fn new(
        apps: Arc<dyn AppDiscovery>,
        launcher: Arc<dyn AppLauncher>,
        icons: Arc<dyn Icons>,
    ) -> Self {
        Self {
            apps,
            launcher,
            icons,
            paths: Mutex::new(HashMap::new()),
        }
    }
}

impl core_apps::InstalledApps for PlatformApps {
    fn discover(&self) -> Result<Vec<core_apps::DiscoveredApp>, InstalledAppsError> {
        let apps = self
            .apps
            .applications()
            .map_err(|error| InstalledAppsError::Scan(error.into()))?;
        *self.paths.lock().expect("app path map not poisoned") = apps
            .iter()
            .map(|app| (app.id.clone(), app.path.clone()))
            .collect();
        Ok(apps
            .into_iter()
            .map(|app| core_apps::DiscoveredApp {
                id: app.id,
                name: app.name,
                path: app.path,
                bundle_id: app.bundle_id,
                keywords: app.keywords,
                icon_path: None,
            })
            .collect())
    }

    fn launch(&self, app_id: &str, limit: &HostOpenLimit) -> Result<(), InstalledAppsError> {
        let path = self
            .paths
            .lock()
            .expect("app path map not poisoned")
            .get(app_id)
            .cloned()
            .ok_or_else(|| {
                InstalledAppsError::Launch(format!("no app `{app_id}` was discovered").into())
            })?;
        self.launcher
            .launch(&path, &platform_limit(limit))
            .map_err(|error| InstalledAppsError::Launch(error.into()))
    }

    fn icon(
        &self,
        app: &core_apps::DiscoveredApp,
    ) -> Result<Option<SystemIcon>, InstalledAppsError> {
        system_icon(self.icons.as_ref(), &app.path)
            .map(Some)
            .map_err(|error| InstalledAppsError::Icon(error.into()))
    }

    fn icon_theme(&self) -> Option<String> {
        self.icons.icon_theme()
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

    fn icon(&self, source: &Path) -> Result<Option<SystemIcon>, SettingsDiscoveryError> {
        system_icon(self.icons.as_ref(), source)
            .map(Some)
            .map_err(|error| SettingsDiscoveryError::Icon(error.into()))
    }

    fn icon_theme(&self) -> Option<String> {
        self.icons.icon_theme()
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

/// The platform's icon for `path`: a picture decoded for core's icon
/// cache, or a template icon as its SVG file.
fn system_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<SystemIcon> {
    match icons
        .file_icon(path, ICON_SIZE)
        .with_context(|| format!("draw the icon of {}", path.display()))?
    {
        IconImage::Png(png) => image::load_from_memory(&png)
            .map(SystemIcon::Picture)
            .with_context(|| format!("decode the icon of {}", path.display())),
        IconImage::TemplateIcon(svg) => Ok(SystemIcon::TemplateIcon(svg)),
    }
}

/// The platform's icon for `path` as a picture, for an icon that must
/// be one: a template icon has no colours of its own to show.
pub(super) fn file_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<DynamicImage> {
    match system_icon(icons, path)? {
        SystemIcon::Picture(picture) => Ok(picture),
        SystemIcon::TemplateIcon(svg) => anyhow::bail!(
            "the icon of {} is the template icon {}, which is no picture",
            path.display(),
            svg.display()
        ),
    }
}

#[cfg(test)]
#[path = "discovery_tests.rs"]
mod tests;
