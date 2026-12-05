// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starts `torchsnap-core` on the `app.torchsnap` profile, the one 0.16
//! used: the data directory, `settings.json` and `control.sock` are
//! shared with it. Returns the ports the app's models use and core's
//! shutdown.
//!
//! The settings store opens first (start step 11), on its own, because
//! the install start-up (step 12) reads it before the gadget host starts.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use gpui::{App, Global};
use tokio::sync::broadcast;
use torchsnap_core::app_dirs::{AppDirs, test_instance_from_env};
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
use torchsnap_core::settings::{FileSettingsStore, Recovered, SettingsInit, SettingsStore};
use torchsnap_core::wasm::logging::channel::LoggingSystem;
use torchsnap_core::welcome::{SEEN_REVISION_KEY, WELCOME_REVISION};
use torchsnap_core::{control, gadget_loader, runtime, wasm};
use torchsnap_platform::{Platform, ResourceName, Resources};

use super::console::{ConsoleHandle, CoreConsole, EarlyConsole};
use super::control_host::{self, GpuiControl};
use super::discovery::{PlatformApps, PlatformPanes};
use super::gadgets::CoreGadgets;
use super::host_services::{GpuiHostServices, HotkeyHandlers};
use super::install::CoreInstall;
use super::launcher::CoreLauncher;
use super::maintenance::CoreMaintenance;
use super::settings::CoreSettings;
use super::shortcuts::CoreShortcuts;
use super::welcome::CoreWelcome;
use crate::app_state::Shutdown;
use crate::bridge::main_thread::MainThread;
use crate::ports::console::ConsolePort;
use crate::ports::gadgets::GadgetsPort;
use crate::ports::install::InstallPort;
use crate::ports::launcher::LauncherPort;
use crate::ports::maintenance::MaintenancePort;
use crate::ports::settings::SettingsPort;
use crate::ports::shortcuts::ShortcutsPort;
use crate::ports::welcome::WelcomePort;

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
    pub welcome: Arc<dyn WelcomePort>,
    pub install: Arc<dyn InstallPort>,
    pub maintenance: Arc<dyn MaintenancePort>,
    pub shutdown: Shutdown,
}

/// Opens `settings.json` in `app_data_dir` and writes the defaults the
/// Tauri build writes at start-up into keys that are missing. A file that
/// does not parse is an error.
pub fn open_settings(app_data_dir: &Path) -> anyhow::Result<Arc<dyn SettingsStore>> {
    open_in(app_data_dir, |path| {
        FileSettingsStore::open(path).map(|store| (store, None))
    })
    .map(|(store, _)| store)
}

/// [`open_settings`] for the start: a file that does not parse is moved
/// aside and the store starts on the defaults (see
/// [`FileSettingsStore::open_or_recover`]). The recovery is returned for
/// the user to be told.
///
/// A damaged file proves the app ran before, so the welcome counts as seen
/// in the fresh settings: it explains a first launch, and this is not one.
pub fn open_settings_or_recover(
    app_data_dir: &Path,
) -> anyhow::Result<(Arc<dyn SettingsStore>, Option<Recovered>)> {
    open_in(app_data_dir, FileSettingsStore::open_or_recover)
}

fn open_in(
    app_data_dir: &Path,
    open: impl FnOnce(PathBuf) -> anyhow::Result<(FileSettingsStore, Option<Recovered>)>,
) -> anyhow::Result<(Arc<dyn SettingsStore>, Option<Recovered>)> {
    std::fs::create_dir_all(app_data_dir).context("create the app data directory")?;
    let (store, recovered) =
        open(app_data_dir.join("settings.json")).context("open settings.json")?;
    let store: Arc<dyn SettingsStore> = Arc::new(store);
    if recovered.is_some() {
        store.set(SEEN_REVISION_KEY, serde_json::Value::from(WELCOME_REVISION));
    }
    keys::ensure_start_defaults(SettingsInit::from_store(&store, "")).apply(&store, "");
    Ok((store, recovered))
}

/// A test instance has no person to open Settings and flip the switch.
fn enable_control_channel(store: &Arc<dyn SettingsStore>) {
    store.set("controlChannel.enabled", serde_json::json!(true));
}

/// Opens the settings store (start step 11). A failure surfaces when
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
    let (store, recovered) =
        open_settings_or_recover(&dirs.app_data_dir).context("open the settings store")?;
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

/// The data directory and the settings store of the open store step,
/// for the console step that runs before core starts.
pub(super) fn opened_parts(cx: &App) -> Option<(PathBuf, Arc<dyn SettingsStore>)> {
    let (dirs, store) = cx.try_global::<OpenedStore>()?.0.as_ref()?.as_ref().ok()?;
    Some((dirs.app_data_dir.clone(), Arc::clone(store)))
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
    // The directories gadget provisioning resolves command rules against,
    // so a review refuses the rules loading would refuse.
    let platform_paths = Arc::new(PlatformPaths {
        home: dirs.home_dir.clone(),
        xdg_config: dirs.config_dir.clone(),
        xdg_data: dirs.data_dir.clone(),
    });
    let bundle = Arc::clone(&platform.bundle);
    let resource_dir = gadget_resource_dir(platform.resources.as_ref());
    let app_discovery = PlatformApps::new(
        Arc::clone(&platform.app_discovery),
        Arc::clone(&platform.icons),
    );
    let settings_discovery = PlatformPanes::new(
        Arc::clone(&platform.settings_discovery),
        Arc::clone(&platform.icons),
    );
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
    metadata_service.start_retention();
    let logging = Arc::new(LoggingSystem::start());

    let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency));
    // Each gadget slot takes the console handle when the gadget is
    // registered, so the handle has to be in before the first one.
    host.set_console(collector.log());
    let maintenance: Arc<dyn MaintenancePort> = Arc::new(CoreMaintenance::new(
        Arc::clone(&frecency),
        Arc::clone(&metadata_service),
    ));
    // The launcher judges which icons the host made against this very
    // cache, the one the gadgets write into.
    let icon_cache = Arc::new(IconCache::new(cache_dir.join("icons")));
    let context = ProvisioningContext {
        services: Arc::clone(&services),
        store: Arc::clone(&settings),
        frecency,
        icon_cache: Arc::clone(&icon_cache),
        metadata_service: Arc::clone(&metadata_service),
    };
    gadget_loader::register_builtin_gadgets(&mut host, &context, app_discovery, settings_discovery);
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
    host.start_gadgets();
    host.start_shortcut_reactor(Arc::clone(&services));
    spawn_settings_dispatch(&settings, Arc::clone(&notifier), Arc::clone(&host));
    let control_host = GpuiControl::new(
        main_thread,
        control_host::socket_location(&app_data_dir),
        app_data_dir.clone(),
        crate::tray::tray_id(cx),
        control_host::commands(cx),
    );
    let control =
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
    );
    let relaunch: super::install::Relaunch = Arc::new(move || {
        let app = bundle.locate().context("locate the app bundle")?;
        bundle.relaunch(&app).context("start the app again")
    });
    let install: Arc<dyn InstallPort> = Arc::new(CoreInstall::start(
        &app_data_dir,
        &app_cache_dir,
        registered,
        Some(platform_paths),
        relaunch,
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
        control,
    };
    Ok(StartedCore {
        launcher,
        settings: Arc::new(CoreSettings::new(settings)),
        gadgets,
        console,
        shortcuts,
        welcome: Arc::new(CoreWelcome::default()),
        install,
        maintenance,
        shutdown: Box::new(move || shutdown.run()),
    })
}

/// What core leaves behind at quit, in the order of the 0.16 shutdown
/// (`RunEvent::Exit` in `548d921b:src-tauri/src/lib.rs`).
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
    fn a_new_profile_has_the_control_channel_off_and_a_test_instance_turns_it_on() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = open_settings(dir.path()).expect("opens");
        assert_eq!(store.get("controlChannel.enabled"), Some(json!(false)));

        enable_control_channel(&store);

        assert_eq!(store.get("controlChannel.enabled"), Some(json!(true)));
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

    fn dirs_in(dir: &tempfile::TempDir) -> AppDirs {
        AppDirs::resolve_in("app.torchsnap", Some(dir.path())).expect("a profile resolves")
    }

    #[test]
    fn a_damaged_settings_file_starts_on_defaults_and_stays_next_to_the_new_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dirs = dirs_in(&dir);
        std::fs::create_dir_all(&dirs.app_data_dir).expect("mkdir");
        std::fs::write(dirs.app_data_dir.join("settings.json"), "{ broken").expect("write");

        let (store, recovered) = open_store_in(&dirs, false).expect("the start goes on");

        let recovered = recovered.expect("the damage is reported");
        assert_eq!(
            std::fs::read_to_string(&recovered.moved_to).expect("kept"),
            "{ broken"
        );
        assert_eq!(store.get("controlChannel.enabled"), Some(json!(false)));
        assert_eq!(
            file_entries(&dirs.app_data_dir.join("settings.json")).get("globalShortcut"),
            Some(&json!("CmdOrCtrl+Shift+Space")),
            "the fresh file holds the defaults"
        );
    }

    #[test]
    fn a_recovered_profile_does_not_get_the_welcome_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dirs = dirs_in(&dir);
        std::fs::create_dir_all(&dirs.app_data_dir).expect("mkdir");
        std::fs::write(dirs.app_data_dir.join("settings.json"), "{ broken").expect("write");

        let (store, _) = open_store_in(&dirs, false).expect("the start goes on");

        assert!(!torchsnap_core::welcome::welcome_due(
            store.get(SEEN_REVISION_KEY).as_ref()
        ));
        assert_eq!(
            file_entries(&dirs.app_data_dir.join("settings.json")).get(SEEN_REVISION_KEY),
            Some(&json!(WELCOME_REVISION)),
            "the answer is written, not only held"
        );
    }

    #[test]
    fn a_new_profile_still_gets_the_welcome_and_reports_no_recovery() {
        let dir = tempfile::tempdir().expect("tempdir");

        let (store, recovered) = open_store_in(&dirs_in(&dir), false).expect("opens");

        assert!(recovered.is_none());
        assert!(torchsnap_core::welcome::welcome_due(
            store.get(SEEN_REVISION_KEY).as_ref()
        ));
    }

    #[test]
    fn a_file_that_cannot_be_read_still_stops_the_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dirs = dirs_in(&dir);
        // A directory where the file belongs cannot be read as a file.
        std::fs::create_dir_all(dirs.app_data_dir.join("settings.json")).expect("mkdir");

        assert!(open_store_in(&dirs, false).is_err());
    }

    #[gpui::test]
    fn the_open_store_step_hands_the_moved_file_on(cx: &mut gpui::TestAppContext) {
        let moved = PathBuf::from("/data/settings.json.broken-20261117-101500");
        cx.update(|cx| {
            assert_eq!(recovered_settings(cx), None);
            cx.set_global(SettingsRecovery(moved.clone()));
            assert_eq!(recovered_settings(cx), Some(moved));
        });
    }

    #[test]
    fn a_broken_settings_file_stops_the_start() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("settings.json"), "{ broken").expect("write");
        assert!(open_settings(dir.path()).is_err());
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "waits for a socket the real server binds on core's runtime"
    )]
    fn the_core_shutdown_removes_the_control_socket() {
        use torchsnap_core::control::handler::ControlError;
        use torchsnap_core::control::host::{ControlHost, HostInfo, StatusReport, WindowInfo};
        use torchsnap_core::control::snapshot::LauncherSnapshot;

        /// A host that only says where its socket is.
        struct SocketOnly(PathBuf);

        impl ControlHost for SocketOnly {
            fn socket_path(&self) -> PathBuf {
                self.0.clone()
            }
            fn status(&self) -> Result<StatusReport, ControlError> {
                unreachable!("no client connects")
            }
            fn show(&self) -> Result<(), ControlError> {
                unreachable!("no client connects")
            }
            fn hide(&self) -> Result<(), ControlError> {
                unreachable!("no client connects")
            }
            fn toggle(&self) -> Result<(), ControlError> {
                unreachable!("no client connects")
            }
            fn dismiss(&self) -> Result<(), ControlError> {
                unreachable!("no client connects")
            }
            fn set_query(&self, _: &str) -> Result<(), ControlError> {
                unreachable!("no client connects")
            }
            fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
                unreachable!("no client connects")
            }
            fn windows(&self) -> Vec<WindowInfo> {
                unreachable!("no client connects")
            }
            fn info(&self) -> Result<HostInfo, ControlError> {
                unreachable!("no client connects")
            }
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let store = open_settings(dir.path()).expect("opens");
        store.set("controlChannel.enabled", json!(true));
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency =
            Arc::new(FrecencyStore::open(dir.path(), &notifier, store.as_ref()).expect("opens"));
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.path().join("website-metadata"), &notifier, 30)
                .expect("starts"),
        );
        let socket = dir.path().join("control.sock");
        let control = control::start_control_server_reactor(
            Arc::new(SocketOnly(socket.clone())),
            &notifier,
            &store,
        );
        runtime::block_on(async {
            for _ in 0..200 {
                if socket.exists() {
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
            }
            panic!("the control server did not open its socket");
        });

        CoreShutdown {
            host: Arc::new(GadgetHost::new(store, frecency)),
            metadata,
            control,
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
