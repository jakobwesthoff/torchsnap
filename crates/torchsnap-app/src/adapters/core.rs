// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starts `torchsnap-core` the way the Tauri build's `setup` does
//! (`src-tauri/src/lib.rs`), minus everything that belongs to windows the
//! GPUI build does not have yet: gadget installation, the settings and
//! update windows. Returns the ports the app's models use and core's
//! shutdown. The data directory, `settings.json` and `control.sock` are
//! the Tauri build's, so both builds see one profile; they must not run at
//! the same time.
//!
//! The settings store opens first (start step 11), on its own, because
//! the install start-up (step 12) reads it before the gadget host starts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{App, Global};
use tokio::sync::broadcast;
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::console::Collector;
use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_core::gadget_install::RegisteredGadgets;
use torchsnap_core::host::{HostEvent, HostServices};
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::paths::PlatformPaths;
use torchsnap_core::settings::dispatch::spawn_settings_dispatch;
use torchsnap_core::settings::keys::{self, SettingKey as _, WebsiteMetadataCacheTtlDays};
use torchsnap_core::settings::notifier::SettingsNotifier;
use torchsnap_core::settings::{FileSettingsStore, SettingsInit, SettingsStore};
use torchsnap_core::wasm::logging::channel::LoggingSystem;
use torchsnap_core::{control, gadget_loader, runtime, wasm};
use torchsnap_platform::{Platform, ResourceName, Resources};

use super::console::{ConsoleHandle, CoreConsole, EarlyConsole};
use super::control_host::GpuiControl;
use super::gadgets::CoreGadgets;
use super::host_services::{GpuiHostServices, HotkeyHandlers};
use super::install::CoreInstall;
use super::launcher::CoreLauncher;
use super::settings::CoreSettings;
use super::shortcuts::CoreShortcuts;
use crate::app_state::Shutdown;
use crate::bridge::main_thread::MainThread;
use crate::ports::console::ConsolePort;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::install::InstallPort;
use crate::ports::launcher::LauncherPort;
use crate::ports::settings::SettingsPort;
use crate::ports::shortcuts::ShortcutsPort;

/// The bundle identifier whose directories the Tauri build uses.
pub(crate) const APP_IDENTIFIER: &str = "app.torchsnap";

/// How many host events a model may fall behind before it resyncs.
const HOST_EVENT_CAPACITY: usize = 16;

/// Keeps the tokio runtime and the logging system alive for the process.
struct CoreRuntime {
    _runtime: tokio::runtime::Runtime,
    _logging: Arc<LoggingSystem>,
}

impl Global for CoreRuntime {}

/// The store opened in step 11, until `start` takes it.
struct OpenedStore(Option<anyhow::Result<(AppDirs, Arc<dyn SettingsStore>)>>);

impl Global for OpenedStore {}

/// Where bundled (System) gadgets come from: the resource directory of
/// the platform, when it holds a `gadgets/` directory. A binary outside a
/// bundle has none unless `TORCHSNAP_RESOURCE_DIR` names one.
fn gadget_resource_dir(resources: &dyn Resources) -> Option<PathBuf> {
    let dir = resources.resource_dir()?;
    dir.join(ResourceName::Gadgets.bundle_path())
        .is_dir()
        .then_some(dir)
}

/// The started core: the ports the models use and core's shutdown for
/// `AppState::on_quit`.
pub struct StartedCore {
    pub launcher: Arc<dyn LauncherPort>,
    pub settings: Arc<dyn SettingsPort>,
    pub gadgets: Arc<dyn GadgetsPort>,
    pub console: Arc<dyn ConsolePort>,
    pub shortcuts: Arc<dyn ShortcutsPort>,
    pub install: Arc<dyn InstallPort>,
    pub shutdown: Shutdown,
}

/// Opens `settings.json` in `app_data_dir` and writes the defaults the
/// Tauri build writes at start-up into keys that are missing.
pub fn open_settings(app_data_dir: &Path) -> anyhow::Result<Arc<dyn SettingsStore>> {
    std::fs::create_dir_all(app_data_dir).context("create the app data directory")?;
    let store: Arc<dyn SettingsStore> = Arc::new(
        FileSettingsStore::open(app_data_dir.join("settings.json"))
            .context("open settings.json")?,
    );
    keys::ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
    Ok(store)
}

/// Opens the settings store (start step 11). A failure surfaces when
/// `start` takes the store.
pub fn open_store(cx: &mut App) {
    let opened = AppDirs::resolve(APP_IDENTIFIER).and_then(|dirs| {
        let store = open_settings(&dirs.app_data_dir)?;
        Ok((dirs, store))
    });
    cx.set_global(OpenedStore(Some(opened)));
}

/// The data directory and the settings store of the open store step,
/// for the console step that runs before core starts.
pub(super) fn opened_parts(cx: &App) -> Option<(PathBuf, Arc<dyn SettingsStore>)> {
    let (dirs, store) = cx.try_global::<OpenedStore>()?.0.as_ref()?.as_ref().ok()?;
    Some((dirs.app_data_dir.clone(), Arc::clone(store)))
}

/// The runtime built by [`start_runtime`], until `start` takes it.
struct EarlyRuntime(Option<tokio::runtime::Runtime>);

impl Global for EarlyRuntime {}

/// Builds core's tokio runtime and installs it as the process-wide one.
/// The console step needs it before core starts, since its follower of
/// the setting runs on it. A second call keeps the first runtime.
pub(super) fn start_runtime(cx: &mut App) -> anyhow::Result<()> {
    if cx.has_global::<EarlyRuntime>() {
        return Ok(());
    }
    let tokio_runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("torchsnap-core")
        .build()
        .context("start the tokio runtime")?;
    runtime::init(tokio_runtime.handle().clone());
    cx.set_global(EarlyRuntime(Some(tokio_runtime)));
    Ok(())
}

pub fn start(
    main_thread: MainThread,
    platform: Platform,
    hotkeys: Arc<HotkeyHandlers>,
    cx: &mut App,
) -> anyhow::Result<StartedCore> {
    let opened = cx
        .has_global::<OpenedStore>()
        .then(|| cx.global_mut::<OpenedStore>().0.take())
        .flatten();
    let (dirs, settings) =
        opened.context("the settings store was not opened before core start")??;

    start_runtime(cx)?;
    let tokio_runtime = cx
        .global_mut::<EarlyRuntime>()
        .0
        .take()
        .context("the tokio runtime was already taken")?;

    // The console step built these right after the store opened. Without
    // it (a start that skipped the step) the console stays off.
    let (collector, notifier) = match cx.try_global::<EarlyConsole>() {
        Some(early) => (early.collector.clone(), Arc::clone(&early.notifier)),
        None => (Collector::new(false), Arc::new(SettingsNotifier::new())),
    };

    let app_data_dir = dirs.app_data_dir.clone();
    let app_cache_dir = dirs.app_cache_dir.clone();
    // The directories gadget provisioning resolves command rules against,
    // so a review refuses the rules loading would refuse.
    let platform_paths = Arc::new(PlatformPaths {
        home: dirs.home_dir.clone(),
        xdg_config: dirs.config_dir.clone(),
        xdg_data: dirs.data_dir.clone(),
    });
    let resource_dir = gadget_resource_dir(platform.resources.as_ref());
    let (host_events, _) = broadcast::channel::<HostEvent>(HOST_EVENT_CAPACITY);

    let services: Arc<dyn HostServices> = Arc::new(GpuiHostServices::new(
        dirs,
        resource_dir.clone(),
        main_thread.clone(),
        platform,
        hotkeys,
        host_events.clone(),
    ));

    let frecency = Arc::new(
        FrecencyStore::open(&app_data_dir, &notifier, settings.as_ref())
            .context("open the frecency store")?,
    );
    let cache_dir = services.app_cache_dir()?;
    let ttl_days = keys::read::<WebsiteMetadataCacheTtlDays>(
        settings.get(WebsiteMetadataCacheTtlDays::KEY).as_ref(),
    )
    .unwrap_or_else(|(default, _)| default);
    let metadata_service = Arc::new(
        WebsiteMetadataService::new(cache_dir.join("website-metadata"), &notifier, ttl_days)
            .context("start the website metadata service")?,
    );
    metadata_service.start_retention();
    let logging = Arc::new(LoggingSystem::start());

    let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
    // Each gadget slot takes the console handle when the gadget is
    // registered, so the handle has to be in before the first one.
    host.set_console(collector.log());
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
        &logging.context().with_console(collector.log()),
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
    let control_host =
        GpuiControl::new(main_thread, app_data_dir.clone(), crate::tray::tray_id(cx));
    let control_socket = torchsnap_core::control::host::ControlHost::socket_path(&control_host);
    control::start_control_server_reactor(Arc::new(control_host), &notifier, &settings);

    cx.set_global(CoreRuntime {
        _runtime: tokio_runtime,
        _logging: logging,
    });
    let console: Arc<dyn ConsolePort> = match cx.try_global::<ConsoleHandle>() {
        Some(handle) => handle.0.clone(),
        None => Arc::new(CoreConsole::new(collector, app_data_dir.clone())),
    };
    let launcher: Arc<dyn LauncherPort> = Arc::new(CoreLauncher::new(
        Arc::clone(&host),
        services,
        Arc::clone(&settings),
        metadata_service.favicon_store(),
    ));
    // The set of gadgets is final once the host started: the registry
    // snapshot stays right for the whole process.
    let registered = RegisteredGadgets::from_host(
        host.gadget_sources(),
        &source_registry
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    );
    let install: Arc<dyn InstallPort> = Arc::new(CoreInstall::start(
        &app_data_dir,
        &app_cache_dir,
        registered,
        Some(platform_paths),
    ));
    let gadgets: Arc<dyn GadgetsPort> = Arc::new(CoreGadgets::new(
        Arc::clone(&host),
        source_registry,
        host_events.clone(),
    ));
    let shortcuts: Arc<dyn ShortcutsPort> =
        Arc::new(CoreShortcuts::new(Arc::clone(&host), host_events));
    let shutdown = CoreShutdown {
        host,
        metadata: metadata_service,
        control_socket,
    };
    Ok(StartedCore {
        launcher,
        settings: Arc::new(CoreSettings::new(settings)),
        gadgets,
        console,
        shortcuts,
        install,
        shutdown: Box::new(move || shutdown.run()),
    })
}

/// What core leaves behind at quit, in the Tauri build's order
/// (`RunEvent::Exit` in `src-tauri/src/lib.rs`).
struct CoreShutdown {
    host: Arc<GadgetHost>,
    metadata: Arc<WebsiteMetadataService>,
    control_socket: PathBuf,
}

impl CoreShutdown {
    fn run(self) {
        self.metadata.teardown();
        self.host.disable_all();
        // The control server removes its socket when it stops; this runs
        // whether or not it got to that.
        remove_socket(&self.control_socket);
    }
}

fn remove_socket(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => log::warn!("{} stays behind: {error}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;

    /// A `settings.json` as Torchsnap 0.16 leaves it: the Tauri store's
    /// flat object with dotted keys, gadget keys and the update answer.
    const PROFILE_0_16: &str = r#"{
  "controlChannel.enabled": false,
  "enabled.calculator": true,
  "enabled.clipboard-manager": false,
  "frecency.enabled": true,
  "gadgets.calculator.historyEnabled": true,
  "gadgets.calculator.retentionDays": 30,
  "gadgets.clipboard-manager.shortcut.open-clipboard": "CmdOrCtrl+Shift+V",
  "globalShortcut": "Alt+Space",
  "mascotMode": "sidekick",
  "randomMascots": false,
  "showNsfwMascots": true,
  "updates.automaticChecks": true,
  "updates.lastCheck": 1763200000,
  "websiteMetadata.cacheTtlDays": 14,
  "welcome.seenRevision": 2
}"#;

    fn file_entries(path: &Path) -> Map<String, Value> {
        serde_json::from_slice(&std::fs::read(path).expect("the file exists"))
            .expect("a flat JSON object")
    }

    #[test]
    fn a_0_16_profile_opens_with_every_value_kept() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("settings.json"), PROFILE_0_16).expect("write");

        let store = open_settings(dir.path()).expect("opens");

        let fixture: Map<String, Value> = serde_json::from_str(PROFILE_0_16).expect("JSON");
        for (key, value) in &fixture {
            assert_eq!(store.get(key).as_ref(), Some(value), "{key}");
        }
        assert_eq!(store.keys().len(), fixture.len(), "no default was added");
    }

    /// What the GPUI build writes must stay readable by 0.16: the same
    /// flat object, every key it did not touch unchanged.
    #[test]
    fn what_the_settings_port_writes_keeps_the_0_16_format() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        std::fs::write(&path, PROFILE_0_16).expect("write");
        let port = CoreSettings::new(open_settings(dir.path()).expect("opens"));

        port.write(vec![
            ("mascotMode".to_owned(), json!("off")),
            ("devConsole.enabled".to_owned(), json!(true)),
            ("updates.lastCheck".to_owned(), Value::Null),
        ])
        .expect("saves");

        let mut expected: Map<String, Value> = serde_json::from_str(PROFILE_0_16).expect("JSON");
        expected.insert("mascotMode".into(), json!("off"));
        expected.insert("devConsole.enabled".into(), json!(true));
        expected.remove("updates.lastCheck");
        assert_eq!(file_entries(&path), expected);
    }

    #[test]
    fn a_new_profile_gets_the_defaults_of_the_tauri_build() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app_data_dir = dir.path().join("app.torchsnap");

        let store = open_settings(&app_data_dir).expect("opens");

        assert_eq!(
            store.get("globalShortcut"),
            Some(json!("CmdOrCtrl+Shift+Space"))
        );
        assert_eq!(store.get("updates.automaticChecks"), None);
    }

    #[test]
    fn a_broken_settings_file_stops_the_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("settings.json"), "{ broken").expect("write");
        assert!(open_settings(dir.path()).is_err());
    }

    #[test]
    fn the_core_shutdown_removes_the_control_socket() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = open_settings(dir.path()).expect("opens");
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency =
            Arc::new(FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens"));
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
                .expect("starts"),
        );
        let socket = dir.path().join("control.sock");
        std::fs::write(&socket, "").expect("a stand-in socket file");

        CoreShutdown {
            host: Arc::new(GadgetHost::new(store, frecency)),
            metadata,
            control_socket: socket.clone(),
        }
        .run();

        assert!(!socket.exists());
    }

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
