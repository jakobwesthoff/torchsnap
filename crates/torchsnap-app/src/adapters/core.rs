// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starts `torchsnap-core` the way the Tauri build's `setup` does
//! (`src-tauri/src/lib.rs`), minus everything that belongs to windows the
//! GPUI build does not have yet: gadget installation, the settings and
//! update windows, the tray. Returns the ports the app's models use and
//! the host's shutdown. The data directory, `settings.json` and
//! `control.sock` are the Tauri build's, so both builds see one profile;
//! they must not run at the same time.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{App, Global};
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_core::host::HostServices;
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::settings::dispatch::spawn_settings_dispatch;
use torchsnap_core::settings::notifier::SettingsNotifier;
use torchsnap_core::settings::{FileSettingsStore, SettingsInit, SettingsStore};
use torchsnap_core::wasm::logging::channel::LoggingSystem;
use torchsnap_core::{control, gadget_loader, runtime, wasm};

use torchsnap_platform::{Platform, ResourceName, Resources};

use super::control_host::GpuiControl;
use super::host_services::{GpuiHostServices, HotkeyHandlers};
use super::launcher::CoreLauncher;
use crate::app_state::Shutdown;
use crate::bridge::main_thread::MainThread;
use crate::ports::launcher::LauncherPort;

/// The bundle identifier whose directories the Tauri build uses.
pub(crate) const APP_IDENTIFIER: &str = "app.torchsnap";

/// Keeps the tokio runtime and the logging system alive for the process.
struct CoreRuntime {
    _runtime: tokio::runtime::Runtime,
    _logging: Arc<LoggingSystem>,
}

impl Global for CoreRuntime {}

/// Where bundled (System) gadgets come from: the resource directory of
/// the platform, when it holds a `gadgets/` directory. A binary outside a
/// bundle has none unless `TORCHSNAP_RESOURCE_DIR` names one.
fn gadget_resource_dir(resources: &dyn Resources) -> Option<PathBuf> {
    let dir = resources.resource_dir()?;
    dir.join(ResourceName::Gadgets.bundle_path())
        .is_dir()
        .then_some(dir)
}

/// The started core: the port the launcher searches with, and the host's
/// shutdown for `AppState::on_quit`.
pub struct StartedCore {
    pub launcher: Arc<dyn LauncherPort>,
    pub shutdown: Shutdown,
}

/// Opens the settings store before the install start-up reads it.
///
/// TODO: open it here and hand it to `start` (F6); `start` opens it today.
pub fn open_store(_cx: &mut App) {}

pub fn start(
    main_thread: MainThread,
    platform: Platform,
    hotkeys: Arc<HotkeyHandlers>,
    cx: &mut App,
) -> anyhow::Result<StartedCore> {
    let tokio_runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("torchsnap-core")
        .build()
        .context("start the tokio runtime")?;
    runtime::init(tokio_runtime.handle().clone());

    let dirs = AppDirs::resolve(APP_IDENTIFIER)?;
    let app_data_dir = dirs.app_data_dir.clone();
    std::fs::create_dir_all(&app_data_dir).context("create the app data directory")?;
    let resource_dir = gadget_resource_dir(platform.resources.as_ref());

    let services: Arc<dyn HostServices> = Arc::new(GpuiHostServices::new(
        dirs,
        resource_dir.clone(),
        main_thread.clone(),
        platform,
        hotkeys,
    ));

    // The defaults the Tauri build writes at start-up.
    let settings: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(app_data_dir.join("settings.json"))
            .context("open settings.json")?,
    );
    SettingsInit::from_store(&settings, "")
        .ensure("globalShortcut", "CmdOrCtrl+Shift+Space")
        .ensure("mascotMode", "center")
        .ensure("randomMascots", true)
        .ensure("showNsfwMascots", true)
        .ensure("controlChannel.enabled", false)
        .ensure("frecency.enabled", true)
        .ensure("websiteMetadata.cacheTtlDays", 30)
        .apply(&settings, "");
    let notifier = Arc::new(SettingsNotifier::new());

    let frecency = Arc::new(
        FrecencyStore::open(&app_data_dir, &notifier, settings.as_ref())
            .context("open the frecency store")?,
    );
    let cache_dir = services.app_cache_dir()?;
    let ttl_days: u32 = settings
        .get("websiteMetadata.cacheTtlDays")
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or(30);
    let metadata_service = Arc::new(
        WebsiteMetadataService::new(cache_dir.join("website-metadata"), &notifier, ttl_days)
            .context("start the website metadata service")?,
    );
    metadata_service.start_retention();
    let logging = Arc::new(LoggingSystem::start());

    let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
    let context = ProvisioningContext {
        services: Arc::clone(&services),
        store: Arc::clone(&settings),
        frecency,
        icon_cache: Arc::new(IconCache::new(cache_dir.join("icons"))),
        metadata_service: Arc::clone(&metadata_service),
    };
    gadget_loader::register_builtin_gadgets(&mut host, &context);
    let source_registry = wasm::source_registry::new_registry();
    if let Err(error) = gadget_loader::load_wasm_gadgets(
        &mut host,
        &logging.context(),
        &source_registry,
        &app_data_dir,
        resource_dir.as_deref(),
        &context,
    ) {
        log::error!("WASM gadgets failed to load: {error:#}");
    }
    host.initialize_and_start(context);
    let host = Arc::new(host);
    host.start_shortcut_reactor(Arc::clone(&services));
    spawn_settings_dispatch(&settings, Arc::clone(&notifier), Arc::clone(&host));
    control::start_control_server_reactor(
        Arc::new(GpuiControl::new(
            main_thread,
            app_data_dir,
            crate::tray::tray_id(cx),
        )),
        &notifier,
        &settings,
    );

    cx.set_global(CoreRuntime {
        _runtime: tokio_runtime,
        _logging: logging,
    });
    let launcher: Arc<dyn LauncherPort> = Arc::new(CoreLauncher::new(
        Arc::clone(&host),
        services,
        settings,
        metadata_service.favicon_store(),
    ));
    Ok(StartedCore {
        launcher,
        shutdown: Box::new(move || host.disable_all()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resource_dir_needs_a_gadgets_directory() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fake = torchsnap_platform::fake::Fake::new();
        assert_eq!(gadget_resource_dir(&fake), None, "no resource dir");
        fake.state().resource_dir = Some(tmp.path().to_owned());
        assert_eq!(gadget_resource_dir(&fake), None, "no gadgets inside");
        std::fs::create_dir(tmp.path().join("gadgets")).expect("create gadgets");
        assert_eq!(gadget_resource_dir(&fake), Some(tmp.path().to_owned()));
    }
}
