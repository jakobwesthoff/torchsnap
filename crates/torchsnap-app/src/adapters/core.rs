// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starts the host crates on the `app.torchsnap` profile. On macOS it is
//! the one 0.16 used: the data directory and `settings.json` are shared
//! with it. Returns the ports the app's models use and core's shutdown.
//!
//! The settings store opens first, in the `open_store` step, on its own,
//! because the `install_startup` step reads it before the gadget host
//! starts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{App, Global};
use tokio::sync::broadcast;
use torchsnap_base::app_dirs::{AppDirs, test_instance_from_env};
use torchsnap_base::console::Collector;
use torchsnap_base::paths::PlatformPaths;
use torchsnap_base::recurring::RecurringWork;
use torchsnap_base::runtime;
use torchsnap_base::settings::keys::{
    self, SettingKey as _, WebsiteMetadataCacheTtlDays, WelcomeSeenRevision,
};
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{
    Durability, FileSettingsStore, Recovered, SettingsInit, SettingsStore,
};
use torchsnap_control as control;
use torchsnap_gadget_host::gadget_loader;
use torchsnap_gadget_host::settings_dispatch::spawn_settings_dispatch;
use torchsnap_gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::host::{HostEvent, HostServices};
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_install::RegisteredGadgets;
use torchsnap_platform::{Platform, ResourceName, Resources};
use torchsnap_updates::welcome::{WELCOME_REVISION, WelcomeState};

use super::clipboard::PlatformClipboard;
use super::console::{ConsoleHandle, CoreConsole, EarlyConsole};
use super::control_host::{self, GpuiControl};
use super::discovery::{PlatformApps, PlatformPanes};
use super::gadgets::CoreGadgets;
use super::host_services::{GpuiHostServices, HotkeyHandlers};
use super::install::{CoreInstall, PlatformProvenance};
use super::launcher::CoreLauncher;
use super::settings::CoreSettings;
use super::shortcuts::CoreShortcuts;
use super::system::{PlatformAppLookup, PlatformSystemActions};
use crate::app_state::Shutdown;
use crate::bridge::main_thread::MainThread;
use crate::ports::console::ConsolePort;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::install::InstallPort;
use crate::ports::launcher::LauncherPort;
use crate::ports::settings::SettingsPort;
use crate::ports::shortcuts::ShortcutsPort;
use torchsnap_builtin_gadgets::ports::system_actions::SystemActions;

/// The bundle identifier whose directories the Tauri build uses.
pub(crate) const APP_IDENTIFIER: &str = "app.torchsnap";

/// How many host events a model may fall behind before it resyncs.
const HOST_EVENT_CAPACITY: usize = 16;

/// Keeps the tokio runtime alive for the process.
struct CoreRuntime {
    _runtime: tokio::runtime::Runtime,
}

impl Global for CoreRuntime {}

/// The store opened in step 11, until `start` takes it.
struct OpenedStore(Option<anyhow::Result<(AppDirs, Arc<dyn SettingsStore>)>>);

impl Global for OpenedStore {}

/// Where bundled (System) gadgets come from: the resource directory of
/// the platform, when it holds a `gadgets/` directory. A binary outside an
/// install has none unless `TORCHSNAP_RESOURCE_DIR` names one.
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
    pub welcome: Arc<WelcomeState>,
    pub install: Arc<dyn InstallPort>,
    pub frecency: Arc<FrecencyStore>,
    pub website_metadata: Arc<WebsiteMetadataService>,
    pub shutdown: Shutdown,
}

/// Opens `settings.json` in `dir` (the app config directory) and writes
/// the defaults the Tauri build writes at start-up into keys that are
/// missing. A file that does not parse is an error.
pub fn open_settings(dir: &Path) -> anyhow::Result<Arc<dyn SettingsStore>> {
    open_in(dir, |path| open_file(path).map(|store| (store, None))).map(|(store, _)| store)
}

/// The app's `settings.json`: a save waits for the disk, so a setting the
/// user changed survives a power loss.
fn open_file(path: PathBuf) -> anyhow::Result<FileSettingsStore> {
    FileSettingsStore::open(path, Durability::Synced)
}

/// [`open_file`] for the start, see [`FileSettingsStore::open_or_recover`].
fn open_file_or_recover(path: PathBuf) -> anyhow::Result<(FileSettingsStore, Option<Recovered>)> {
    FileSettingsStore::open_or_recover(path, Durability::Synced)
}

/// [`open_settings`] for the start: a file that does not parse is moved
/// aside and the store starts on the defaults (see
/// [`FileSettingsStore::open_or_recover`]). The recovery is returned for
/// the user to be told.
///
/// A damaged file proves the app ran before, so the welcome counts as seen
/// in the fresh settings: it explains a first launch, and this is not one.
pub fn open_settings_or_recover(
    dir: &Path,
) -> anyhow::Result<(Arc<dyn SettingsStore>, Option<Recovered>)> {
    open_in(dir, open_file_or_recover)
}

fn open_in(
    dir: &Path,
    open: impl FnOnce(PathBuf) -> anyhow::Result<(FileSettingsStore, Option<Recovered>)>,
) -> anyhow::Result<(Arc<dyn SettingsStore>, Option<Recovered>)> {
    std::fs::create_dir_all(dir).context("create the app config directory")?;
    let (store, recovered) = open(dir.join("settings.json")).context("open settings.json")?;
    let store: Arc<dyn SettingsStore> = Arc::new(store);
    if recovered.is_some() {
        store.set(
            WelcomeSeenRevision::KEY,
            serde_json::Value::from(WELCOME_REVISION),
        );
    }
    keys::ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
    Ok((store, recovered))
}

/// A test instance has no person to open Settings and flip the switches.
fn enable_control_channel(store: &Arc<dyn SettingsStore>) {
    store.set(keys::ControlChannelEnabled::KEY, serde_json::json!(true));
    store.set(keys::ControlChannelViewTrace::KEY, serde_json::json!(true));
}

/// Opens the settings store. A failure surfaces when
/// `start` takes the store.
pub fn open_store(cx: &mut App) {
    // The flag is checked before any file is touched: an instance that
    // is refused must not have created a profile in the user's own
    // directory.
    let opened = test_instance_from_env().and_then(|test_instance| {
        let dirs = AppDirs::resolve(APP_IDENTIFIER).context("resolve the app directories")?;
        let (store, recovered) = open_store_in(&dirs, test_instance)?;
        if let Some(recovered) = recovered {
            cx.set_global(SettingsRecovery(recovered.moved_to));
        }
        Ok((dirs, store))
    });
    cx.set_global(OpenedStore(Some(opened)));
}

/// [`open_store`] without the globals: opens the store in `dirs` and logs
/// a recovery.
fn open_store_in(
    dirs: &AppDirs,
    test_instance: bool,
) -> anyhow::Result<(Arc<dyn SettingsStore>, Option<Recovered>)> {
    // Later steps open stores in the app data directory and, on Linux,
    // bind the control socket there without creating it, so it exists
    // from here on, as the settings directory does.
    std::fs::create_dir_all(&dirs.app_data_dir).context("create the app data directory")?;
    let (store, recovered) =
        open_settings_or_recover(&dirs.app_config_dir).context("open the settings store")?;
    if let Some(recovered) = &recovered {
        log::warn!(
            "settings.json was damaged ({}); it was moved to {} and the settings start on their defaults",
            recovered.error,
            recovered.moved_to.display()
        );
    }
    if test_instance {
        enable_control_channel(&store);
    }
    Ok((store, recovered))
}

/// Where the damaged `settings.json` was moved to, when the open store
/// step recovered from one.
pub(crate) struct SettingsRecovery(pub(crate) PathBuf);

impl Global for SettingsRecovery {}

/// The file a damaged `settings.json` was moved to at start, if one was.
pub(crate) fn recovered_settings(cx: &App) -> Option<PathBuf> {
    cx.try_global::<SettingsRecovery>()
        .map(|recovery| recovery.0.clone())
}

/// The log directory, which holds `crash.log` and `crash.seen`, and the
/// settings store of the open store step, for the console step that runs
/// before core starts.
pub(super) fn opened_parts(cx: &App) -> Option<(PathBuf, Arc<dyn SettingsStore>)> {
    let (dirs, store) = cx.try_global::<OpenedStore>()?.0.as_ref()?.as_ref().ok()?;
    Some((dirs.log_dir.clone(), Arc::clone(store)))
}

/// The data directory and the settings store `start` took, for the steps
/// after core's start that build on them (the updater).
struct StartedStore {
    data_dir: PathBuf,
    settings: Arc<dyn SettingsStore>,
}

impl Global for StartedStore {}

/// The data directory and the settings store core runs on. `None` before
/// core started.
pub(crate) fn started_store(cx: &App) -> Option<(PathBuf, Arc<dyn SettingsStore>)> {
    let started = cx.try_global::<StartedStore>()?;
    Some((started.data_dir.clone(), Arc::clone(&started.settings)))
}

/// The data and cache directories and the settings store of the open
/// store step, for the install start-up that runs before core starts.
pub(crate) fn opened_install_parts(cx: &App) -> Option<(PathBuf, PathBuf, Arc<dyn SettingsStore>)> {
    let (dirs, store) = cx.try_global::<OpenedStore>()?.0.as_ref()?.as_ref().ok()?;
    Some((
        dirs.app_data_dir.clone(),
        dirs.app_cache_dir.clone(),
        Arc::clone(store),
    ))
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
        .thread_name(runtime::APP_RUNTIME_THREAD)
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
    let (dirs, settings) = opened
        .context("the settings store was not opened before core start")?
        .context("open the settings store")?;

    start_runtime(cx).context("start the tokio runtime")?;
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
    cx.set_global(StartedStore {
        data_dir: app_data_dir.clone(),
        settings: Arc::clone(&settings),
    });
    let app_cache_dir = dirs.app_cache_dir.clone();
    let log_dir = dirs.log_dir.clone();
    // The directories gadget provisioning resolves command rules against,
    // so a review refuses the rules loading would refuse.
    let platform_paths = Arc::new(PlatformPaths {
        home: dirs.home_dir.clone(),
        xdg_config: dirs.config_dir.clone(),
        xdg_data: dirs.data_dir.clone(),
    });
    let own_dirs = dirs.own_dirs();
    let command_profile = crate::platform::command_profile(&dirs.home_dir);
    let bundle = Arc::clone(&platform.bundle);
    let resource_dir = gadget_resource_dir(platform.resources.as_ref());
    let app_discovery = PlatformApps::new(
        Arc::clone(&platform.app_discovery),
        Arc::clone(&platform.app_launcher),
        Arc::clone(&platform.icons),
    );
    let settings_discovery = PlatformPanes::new(
        Arc::clone(&platform.system_settings),
        Arc::clone(&platform.icons),
    );
    let clipboard = Arc::new(PlatformClipboard(Arc::clone(&platform.clipboard)));
    let system_actions: Arc<dyn SystemActions> = Arc::new(PlatformSystemActions::new(&platform));
    let provenance = Arc::new(PlatformProvenance::new(Arc::clone(&platform.downloads)));
    let app_lookup = Arc::new(PlatformAppLookup::new(
        Arc::clone(&platform.applications),
        Arc::clone(&platform.icons),
    ));
    let (host_events, _) = broadcast::channel::<HostEvent>(HOST_EVENT_CAPACITY);

    // The launcher window counts the user's interactions, and the host
    // services judge a gadget's late effects against the same count.
    let interactions = crate::interaction::InteractionCounter::default();
    cx.set_global(interactions.clone());
    let services: Arc<dyn HostServices> = Arc::new(GpuiHostServices::new(
        dirs,
        resource_dir.clone(),
        main_thread.clone(),
        platform,
        hotkeys,
        host_events.clone(),
        interactions,
    ));

    let frecency = Arc::new(
        FrecencyStore::open(&app_data_dir, &notifier, settings.as_ref())
            .context("open the frecency store")?,
    );
    // One service runs the host's recurring jobs: the frecency age sweep
    // here and the website metadata cleanup below.
    let recurring_work = RecurringWork::system();
    frecency.start_age_sweep(&recurring_work);
    let cache_dir = services
        .app_cache_dir()
        .context("resolve the app cache directory")?;
    let ttl_days = keys::read::<WebsiteMetadataCacheTtlDays>(
        settings.get(WebsiteMetadataCacheTtlDays::KEY).as_ref(),
    )
    .unwrap_or_else(|(default, _)| default);
    let metadata_service = Arc::new(
        WebsiteMetadataService::new(cache_dir.join("website-metadata"), &notifier, ttl_days)
            .context("start the website metadata service")?,
    );
    metadata_service.start_retention(&recurring_work);

    let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
    // Each gadget slot takes the console handle when the gadget is
    // registered, so the handle has to be in before the first one.
    host.set_console(collector.log());
    // The launcher judges which icons the host made against this very
    // cache, the one the gadgets write into.
    let icon_cache = Arc::new(IconCache::new(cache_dir.join("icons")).with_app_lookup(app_lookup));
    let maintenance_frecency = Arc::clone(&frecency);
    let maintenance_metadata = Arc::clone(&metadata_service);
    let context = ProvisioningContext {
        services: Arc::clone(&services),
        store: Arc::clone(&settings),
        frecency,
        icon_cache: Arc::clone(&icon_cache),
        metadata_service: Arc::clone(&metadata_service),
        migration_limit: torchsnap_gadget_host::MIGRATION_TIMEOUT,
        command_profile,
    };
    gadget_loader::register_builtin_gadgets(
        &mut host,
        &context,
        app_discovery,
        settings_discovery,
        clipboard,
        system_actions,
    );
    let source_registry = torchsnap_gadget_services::gadget_source::source_registry::new_registry();
    if let Err(error) = gadget_loader::load_wasm_gadgets(
        &mut host,
        &collector.log(),
        &source_registry,
        &app_data_dir,
        resource_dir.as_deref(),
        &context,
        torchsnap_gadget_runtime::runtime::Compiler::bundled(),
    ) {
        log::error!("WASM gadgets failed to load: {error:#}");
    }
    host.initialize_and_start(context);
    let host = Arc::new(host);
    host.start_gadgets();
    host.start_shortcut_reactor(Arc::clone(&services));
    spawn_settings_dispatch(&settings, Arc::clone(&notifier), Arc::clone(&host));
    let control_host = GpuiControl::new(
        main_thread,
        crate::platform::control_socket(),
        app_data_dir.clone(),
        crate::tray::tray_id(cx),
        control_host::commands(cx),
    );
    let control =
        control::start_control_server_reactor(Arc::new(control_host), &notifier, &settings);
    let switch = |key: &str| {
        settings
            .get(key)
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or(false)
    };
    control_host::follow_switches(
        &notifier,
        control_host::Switches {
            channel: switch(keys::ControlChannelEnabled::KEY),
            trace: switch(keys::ControlChannelViewTrace::KEY),
        },
    );

    cx.set_global(CoreRuntime {
        _runtime: tokio_runtime,
    });
    let console: Arc<dyn ConsolePort> = match cx.try_global::<ConsoleHandle>() {
        Some(handle) => handle.0.clone(),
        None => Arc::new(CoreConsole::new(collector, log_dir)),
    };
    let launcher: Arc<dyn LauncherPort> = Arc::new(CoreLauncher::new(
        Arc::clone(&host),
        Arc::clone(&services),
        metadata_service.favicon_store(),
        icon_cache,
        Arc::clone(&source_registry),
    ));
    // The set of gadgets is final once the host started: the registry
    // snapshot stays right for the whole process.
    let registered = RegisteredGadgets::from_host(
        host.gadget_sources(),
        &source_registry
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
    )
    .with_bundled_ids(gadget_loader::bundled_gadget_ids())
    .with_bundled_names(host.bundled_names().to_vec());
    let relaunch: super::install::Relaunch = Arc::new(move || {
        let app = bundle.locate().context("locate the app bundle")?;
        bundle.relaunch(&app).context("start the app again")
    });
    let install: Arc<dyn InstallPort> = Arc::new(CoreInstall::start(
        &app_data_dir,
        &app_cache_dir,
        registered,
        Some(platform_paths),
        own_dirs,
        provenance,
        relaunch,
    ));
    let gadgets: Arc<dyn GadgetsPort> = Arc::new(CoreGadgets::new(
        Arc::clone(&host),
        source_registry,
        host_events.clone(),
    ));
    let shortcuts: Arc<dyn ShortcutsPort> =
        Arc::new(CoreShortcuts::new(Arc::clone(&host), services, host_events));
    let shutdown = CoreShutdown {
        host,
        metadata: metadata_service,
        control,
    };
    Ok(StartedCore {
        launcher,
        settings: Arc::new(CoreSettings::new(settings)),
        gadgets,
        console,
        shortcuts,
        welcome: Arc::default(),
        install,
        frecency: maintenance_frecency,
        website_metadata: maintenance_metadata,
        shutdown: Box::new(move || shutdown.run()),
    })
}

/// What core leaves behind at quit, in the order of the 0.16 shutdown
/// (`RunEvent::Exit` in `7181e771:src-tauri/src/lib.rs`).
struct CoreShutdown {
    host: Arc<GadgetHost>,
    metadata: Arc<WebsiteMetadataService>,
    control: control::ControlHandle,
}

impl CoreShutdown {
    fn run(self) {
        self.metadata.teardown();
        self.host.disable_all();
        self.control.stop();
    }
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
