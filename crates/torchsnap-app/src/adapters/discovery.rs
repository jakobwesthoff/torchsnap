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
use torchsnap_core::platform::app_discovery::{self as core_apps, AppDiscoveryError};
use torchsnap_core::platform::settings_discovery::{self as core_panes, SettingsDiscoveryError};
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
fn file_icon(icons: &dyn Icons, path: &Path) -> anyhow::Result<DynamicImage> {
    let png = icons
        .file_icon_png(path, ICON_SIZE)
        .with_context(|| format!("draw the icon of {}", path.display()))?;
    image::load_from_memory(&png).with_context(|| format!("decode the icon of {}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use torchsnap_core::error::{Chain, find_source};
    use torchsnap_core::platform::app_discovery::AppDiscovery as CoreAppDiscovery;
    use torchsnap_core::platform::settings_discovery::SettingsDiscovery as CoreSettingsDiscovery;
    use torchsnap_platform::fake::Fake;
    use torchsnap_platform::{DiscoveredApp, PlatformError, SettingsPane};

    use super::*;

    fn png(side: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(side, side, image::Rgba([1, 2, 3, 255]));
        let mut bytes = Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("encode a PNG");
        bytes.into_inner()
    }

    fn safari() -> DiscoveredApp {
        DiscoveredApp {
            name: "Safari".to_owned(),
            path: PathBuf::from("/Applications/Safari.app"),
            bundle_id: Some("com.apple.Safari".to_owned()),
        }
    }

    fn wifi() -> SettingsPane {
        SettingsPane {
            id: "com.apple.wifi-settings-extension".to_owned(),
            name: "Wi-Fi".to_owned(),
            url: "x-apple.systempreferences:com.apple.wifi-settings-extension".to_owned(),
            bundle: PathBuf::from("/System/Library/ExtensionKit/Extensions/Wi-Fi.appex"),
        }
    }

    fn apps_of(fake: &Fake) -> PlatformApps {
        let platform = fake.platform();
        PlatformApps::new(platform.app_discovery, platform.icons)
    }

    fn panes_of(fake: &Fake) -> PlatformPanes {
        let platform = fake.platform();
        PlatformPanes::new(platform.settings_discovery, platform.icons)
    }

    #[test]
    fn an_app_is_known_by_its_bundle_path() {
        let fake = Fake::new();
        fake.state().apps = vec![safari()];

        let apps = apps_of(&fake).discover().expect("the fake lists its apps");

        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].id, "/Applications/Safari.app");
        assert_eq!(apps[0].name, "Safari");
        assert_eq!(apps[0].path, PathBuf::from("/Applications/Safari.app"));
        assert_eq!(apps[0].bundle_id.as_deref(), Some("com.apple.Safari"));
        assert_eq!(apps[0].icon_path, None);
    }

    #[test]
    fn a_failed_app_listing_is_an_error() {
        let fake = Fake::new();
        fake.fail("AppDiscovery::applications");

        let error = apps_of(&fake)
            .discover()
            .err()
            .expect("the failure reaches the gadget");

        assert!(matches!(error, AppDiscoveryError::Scan(_)), "{error}");
        assert_eq!(
            Chain(&error).to_string(),
            "list the installed applications: AppDiscovery::applications failed: set to fail by the test"
        );
        assert!(find_source::<PlatformError>(&error).is_some(), "{error}");
    }

    #[test]
    fn an_app_icon_is_the_decoded_file_icon_at_the_cache_size() {
        let fake = Fake::new();
        fake.state().apps = vec![safari()];
        fake.state()
            .file_icons
            .insert(PathBuf::from("/Applications/Safari.app"), png(4));
        let apps = apps_of(&fake);
        let app = apps.discover().expect("listed").remove(0);

        let icon = apps.icon(&app).expect("drawn").expect("an icon");

        assert_eq!((icon.width(), icon.height()), (4, 4));
        assert!(
            fake.calls().contains(&format!(
                "Icons::file_icon_png /Applications/Safari.app {ICON_SIZE}"
            )),
            "{:?}",
            fake.calls()
        );
    }

    #[test]
    fn an_icon_that_cannot_be_drawn_is_an_error() {
        let fake = Fake::new();
        fake.state().apps = vec![safari()];
        let apps = apps_of(&fake);
        let app = apps.discover().expect("listed").remove(0);

        let error = apps.icon(&app).expect_err("no icon was set");

        assert!(matches!(error, AppDiscoveryError::Icon(_)), "{error}");
        assert!(
            Chain(&error)
                .to_string()
                .contains("/Applications/Safari.app"),
            "{}",
            Chain(&error)
        );
    }

    #[test]
    fn a_pane_carries_its_bundle_as_the_icon_source() {
        let fake = Fake::new();
        fake.state().settings_panes = vec![wifi()];

        let panes = panes_of(&fake)
            .discover()
            .expect("the fake lists its panes");

        assert_eq!(panes.len(), 1);
        assert_eq!(panes[0].id, "com.apple.wifi-settings-extension");
        assert_eq!(panes[0].name, "Wi-Fi");
        assert_eq!(
            panes[0].icon_source,
            PathBuf::from("/System/Library/ExtensionKit/Extensions/Wi-Fi.appex")
        );
        assert_eq!(panes[0].icon_path, None);
    }

    #[test]
    fn a_pane_icon_is_drawn_from_its_bundle() {
        let fake = Fake::new();
        fake.state().settings_panes = vec![wifi()];
        fake.state().file_icons.insert(wifi().bundle, png(2));
        let panes = panes_of(&fake);
        let pane = panes.discover().expect("listed").remove(0);

        let icon = panes
            .icon(&pane.icon_source)
            .expect("drawn")
            .expect("an icon");

        assert_eq!((icon.width(), icon.height()), (2, 2));
    }

    #[test]
    fn a_discovered_pane_opens_through_its_url() {
        let fake = Fake::new();
        fake.state().settings_panes = vec![wifi()];
        let panes = panes_of(&fake);
        panes.discover().expect("listed");

        assert_eq!(
            panes
                .pane_url("com.apple.wifi-settings-extension")
                .expect("a known pane"),
            "x-apple.systempreferences:com.apple.wifi-settings-extension"
        );
    }

    #[test]
    fn a_pane_that_was_not_discovered_has_no_url() {
        let fake = Fake::new();
        let panes = panes_of(&fake);
        panes.discover().expect("listed");

        let error = panes
            .pane_url("com.apple.unknown")
            .expect_err("nothing was discovered");

        assert!(
            matches!(error, SettingsDiscoveryError::PaneUrl(_)),
            "{error}"
        );
        assert!(Chain(&error).to_string().contains("com.apple.unknown"));
    }

    #[test]
    fn a_failed_pane_listing_is_an_error_and_keeps_the_known_urls() {
        let fake = Fake::new();
        fake.state().settings_panes = vec![wifi()];
        let panes = panes_of(&fake);
        panes.discover().expect("listed");
        fake.fail("SettingsDiscovery::panes");

        let error = panes
            .discover()
            .err()
            .expect("the failure reaches the gadget");

        assert!(matches!(error, SettingsDiscoveryError::Scan(_)), "{error}");
        assert_eq!(
            Chain(&error).to_string(),
            "list the settings panes: SettingsDiscovery::panes failed: set to fail by the test"
        );
        assert!(find_source::<PlatformError>(&error).is_some(), "{error}");
        assert!(panes.pane_url("com.apple.wifi-settings-extension").is_ok());
    }
}
