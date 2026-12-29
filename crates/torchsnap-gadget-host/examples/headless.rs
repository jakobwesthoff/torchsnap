// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A launcher without a window: the smallest embedding of the core.
//!
//! It wires the same pieces a native launcher needs (settings store,
//! frecency, gadget host with the built-in and WASM gadgets, the
//! control server) and answers one query on the command line.
//!
//! ```text
//! cargo build -p torchsnap-gadget-host --example headless \
//!     $(tools/list-helpers --cargo-args)
//! target/debug/examples/headless --data-dir /tmp/headless clipboard
//! target/debug/examples/headless --data-dir /tmp/headless --serve
//! ```
//!
//! WASM gadgets compile in the compile helper, which the example finds
//! in `target/debug`. One cargo call builds the example and the helpers
//! with the same wasmtime features, as the helper's engine hash must
//! match the example's (`just start` builds the app the same way).
//!
//! `--serve` keeps running and opens `control.sock` in the data
//! directory, so `status`, `show`, `query` and `snapshot` can be tried
//! with `nc -U`. Without `--data-dir` a temporary directory is used, so
//! the profile of an installed Torchsnap is never touched by accident.
//!
//! Installed apps and system settings panes are found by the embedding
//! application's discoveries. This one has none, so the app launcher
//! and the system settings gadget list nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use serde_json::json;
use torchsnap_base::app_dirs::AppDirs;
use torchsnap_base::console::Collector;
use torchsnap_base::error::SharedError;
use torchsnap_base::runtime;
use torchsnap_base::settings::keys::{GlobalShortcut, SettingKey as _};
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_base::settings::{Durability, FileSettingsStore, SettingsInit, SettingsStore};
use torchsnap_builtin_gadgets::ports::clipboard::SystemClipboard;
use torchsnap_builtin_gadgets::ports::installed_apps::{
    DiscoveredApp, InstalledApps, InstalledAppsError,
};
use torchsnap_builtin_gadgets::ports::settings_discovery::{
    SettingsDiscovery, SettingsDiscoveryError, SettingsPane,
};
use torchsnap_control as control;
use torchsnap_control::handler::ControlError;
use torchsnap_control::host::{BuildInfo, ControlHost, HostInfo, StatusReport, WindowInfo};
use torchsnap_control::snapshot::{LauncherSnapshot, SnapshotEntry};
use torchsnap_gadget_host::gadget_loader;
use torchsnap_gadget_host::settings_dispatch::spawn_settings_dispatch;
use torchsnap_gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_manifest::permissions::{LaunchableKind, SystemAction};
use torchsnap_gadget_services::gadget_source::source_registry::GadgetSources;
use torchsnap_gadget_services::host_api::clipboard::{
    ClipContent, OnChange, WatchHandle, WriteMarks,
};
use torchsnap_gadget_services::host_api::commands::types::SearchMessage;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::host::{
    HostError, HostLaunchable, HostServices, OpenLimit, PickedPath, ShortcutRegistration,
};
use torchsnap_gadget_services::host_api::sinks::SinkClosed;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;

/// The discoveries of a process without a desktop: they find nothing.
struct NoDesktop;

impl InstalledApps for NoDesktop {
    fn discover(&self) -> Result<Vec<DiscoveredApp>, InstalledAppsError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _app: &DiscoveredApp,
    ) -> Result<Option<torchsnap_builtin_gadgets::ports::icon::SystemIcon>, InstalledAppsError>
    {
        Ok(None)
    }

    fn launch(
        &self,
        _app_id: &str,
        _limit: &torchsnap_gadget_services::host_api::host::OpenLimit,
    ) -> Result<(), InstalledAppsError> {
        Ok(())
    }
}

impl SystemClipboard for NoDesktop {
    fn watch(&self, _on_change: OnChange) -> anyhow::Result<WatchHandle> {
        Ok(WatchHandle::new(|| {}))
    }

    fn write(&self, _contents: Vec<ClipContent>, _marks: &WriteMarks) -> anyhow::Result<()> {
        anyhow::bail!("a process without a desktop has no clipboard")
    }
}

impl SettingsDiscovery for NoDesktop {
    fn discover(&self) -> Result<Vec<SettingsPane>, SettingsDiscoveryError> {
        Ok(Vec::new())
    }

    fn icon(
        &self,
        _source: &std::path::Path,
    ) -> Result<Option<torchsnap_builtin_gadgets::ports::icon::SystemIcon>, SettingsDiscoveryError>
    {
        Ok(None)
    }

    fn open(&self, pane_id: &str, _limit: &OpenLimit) -> Result<(), SettingsDiscoveryError> {
        Err(SettingsDiscoveryError::Open(
            format!("no settings pane `{pane_id}` without a desktop").into(),
        ))
    }
}

/// The host services of a process without windows: everything that needs
/// a desktop says so.
struct HeadlessServices;

/// The directories of a process whose whole profile is `data_dir`: its
/// own files lie inside it.
fn headless_dirs(data_dir: &std::path::Path) -> AppDirs {
    AppDirs {
        home_dir: data_dir.join("home"),
        config_dir: data_dir.join("config"),
        data_dir: data_dir.join("data"),
        app_config_dir: data_dir.to_owned(),
        app_data_dir: data_dir.to_owned(),
        app_cache_dir: data_dir.join("cache"),
        log_dir: data_dir.join("logs"),
    }
}

impl HostServices for HeadlessServices {
    fn open_url(&self, _url: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        Err(HostError::OpenUrl(
            "a headless launcher opens nothing".into(),
        ))
    }
    fn open_path(&self, _path: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        Err(HostError::OpenPath(
            "a headless launcher opens nothing".into(),
        ))
    }
    fn reveal_path(&self, _path: &str, _limit: &OpenLimit) -> Result<(), HostError> {
        Err(HostError::RevealPath(
            "a headless launcher reveals nothing".into(),
        ))
    }
    fn write_clipboard(
        &self,
        _contents: Vec<ClipContent>,
        _marks: &WriteMarks,
    ) -> Result<(), HostError> {
        Err(HostError::Clipboard(
            "a headless launcher has no clipboard".into(),
        ))
    }
    fn pick_file(&self, _prompt: &str) -> tokio::sync::oneshot::Receiver<PickedPath> {
        let (answer, panel) = tokio::sync::oneshot::channel();
        // The receiver is held here, so the send cannot fail.
        answer
            .send(Err(HostError::PickFile(
                "a headless launcher has no file panel".into(),
            )))
            .expect("the receiver is still here");
        panel
    }
    fn system_actions(&self) -> Vec<SystemAction> {
        Vec::new()
    }
    fn start_system_action(
        &self,
        action: SystemAction,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        let (answer, receiver) = tokio::sync::oneshot::channel();
        // The receiver is held here, so the send cannot fail.
        answer
            .send(Err(HostError::SystemAction(
                format!("a headless launcher does not run {}", action.name()).into(),
            )))
            .expect("the receiver is still here");
        receiver
    }
    fn dark_mode(&self) -> Option<bool> {
        None
    }
    fn start_set_dark_mode(
        &self,
        _enabled: bool,
    ) -> tokio::sync::oneshot::Receiver<Result<(), HostError>> {
        let (answer, receiver) = tokio::sync::oneshot::channel();
        // The receiver is held here, so the send cannot fail.
        answer
            .send(Err(HostError::DarkMode(
                "a headless launcher does not change dark mode".into(),
            )))
            .expect("the receiver is still here");
        receiver
    }
    fn start_list_launchables(
        &self,
        _kind: LaunchableKind,
        _icon_drawn: Box<dyn Fn() + Send>,
    ) -> tokio::sync::oneshot::Receiver<Result<Vec<HostLaunchable>, HostError>> {
        let (answer, receiver) = tokio::sync::oneshot::channel();
        // The receiver is held here, so the send cannot fail.
        answer
            .send(Ok(Vec::new()))
            .expect("the receiver is still here");
        receiver
    }
    fn open_launchable(
        &self,
        _kind: LaunchableKind,
        _id: &str,
        _limit: &OpenLimit,
    ) -> Result<(), HostError> {
        Err(HostError::Launchables(
            "a headless launcher opens nothing".into(),
        ))
    }
    fn launchable_icon(&self, _reference: &str) -> Option<EntryIcon> {
        None
    }
    fn quit(&self) {
        std::process::exit(0);
    }
    fn show_settings(&self, gadget_id: Option<&GadgetId>) {
        eprintln!("settings requested: {gadget_id:?}");
    }
    fn show_devtools(&self) {
        eprintln!("developer tools requested");
    }
    fn check_for_updates(&self) {
        eprintln!("update check requested");
    }
    fn on_launcher_shortcut(&self) {}
    fn show_launcher_with_gadget_view(
        &self,
        _gadget_id: &GadgetId,
        _request: torchsnap_gadget_services::host_api::commands::types::ViewRequest,
    ) {
    }
    fn register_shortcuts(
        &self,
        _registrations: Vec<ShortcutRegistration>,
    ) -> Result<BTreeMap<String, SharedError>, HostError> {
        Ok(BTreeMap::new())
    }
    fn interaction_stamp(
        &self,
    ) -> Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp> {
        None
    }
    fn apply_gadget_effects(
        &self,
        gadget_id: &GadgetId,
        _stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
        _effects: Vec<torchsnap_gadget_ui::Effect>,
    ) {
        eprintln!("effects of a background call of {gadget_id} dropped: no launcher");
    }
}

/// What the control server drives: a launcher that is "visible" when
/// `show` was called and whose results are the last query's.
struct HeadlessControl {
    host: Arc<GadgetHost>,
    socket: PathBuf,
    visible: AtomicBool,
    last: Mutex<LauncherSnapshot>,
}

impl HeadlessControl {
    fn run_query(&self, text: &str) -> Vec<SnapshotEntry> {
        let entries = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&entries);
        let sink = move |message: SearchMessage| -> Result<(), SinkClosed> {
            if let SearchMessage::SearchResults { entries: batch, .. } = message {
                let mut entries = kept.lock().expect("not poisoned");
                entries.extend((0..batch.len()).map(|at| {
                    let row = batch.row(at);
                    SnapshotEntry {
                        source: row.source.clone(),
                        id: row.id.clone(),
                        title: row.title.into_owned(),
                        subtitle: row.subtitle.map(str::to_owned),
                        icon: None,
                        actions: Vec::new(),
                    }
                }));
            }
            Ok(())
        };
        runtime::block_on(self.host.search(text, Arc::new(sink)));
        std::mem::take(&mut *entries.lock().expect("not poisoned"))
    }
}

impl ControlHost for HeadlessControl {
    fn socket_path(&self) -> PathBuf {
        self.socket.clone()
    }
    fn status(&self) -> Result<StatusReport, ControlError> {
        Ok(StatusReport {
            visible: self.visible.load(Ordering::SeqCst),
            focused: self.visible.load(Ordering::SeqCst),
            ready: true,
        })
    }
    fn show(&self) -> Result<(), ControlError> {
        self.visible.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn hide(&self) -> Result<(), ControlError> {
        self.visible.store(false, Ordering::SeqCst);
        Ok(())
    }
    fn toggle(&self) -> Result<(), ControlError> {
        self.visible.fetch_xor(true, Ordering::SeqCst);
        Ok(())
    }
    fn dismiss(&self) -> Result<(), ControlError> {
        *self.last.lock().expect("not poisoned") = empty_snapshot("");
        self.hide()
    }
    fn set_query(&self, text: &str) -> Result<(), ControlError> {
        let results = self.run_query(text);
        *self.last.lock().expect("not poisoned") = LauncherSnapshot {
            results,
            ..empty_snapshot(text)
        };
        Ok(())
    }
    fn snapshot(&self) -> Result<LauncherSnapshot, ControlError> {
        Ok(self.last.lock().expect("not poisoned").clone())
    }
    fn windows(&self) -> Vec<WindowInfo> {
        // This host has no windows, so it has no kinds of them to list.
        Vec::new()
    }
    fn info(&self) -> Result<HostInfo, ControlError> {
        Ok(HostInfo {
            build: BuildInfo {
                // This host is no release build. It has no app version to
                // report, so it names none.
                version: "none",
                git_hash: "headless",
            },
            data_dir: self.socket.parent().map(PathBuf::from).unwrap_or_default(),
            tray_id: None,
            display: None,
        })
    }
}

fn empty_snapshot(query: &str) -> LauncherSnapshot {
    LauncherSnapshot {
        query: query.to_string(),
        searching: false,
        results: Vec::new(),
        selected_index: None,
        inline_view: None,
        inline_view_selected: false,
        gadget_view: None,
        content_visible: true,
        input_focused: true,
    }
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut data_dir, mut serve, mut query) = (None, false, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data-dir" => data_dir = args.next().map(PathBuf::from),
            "--serve" => serve = true,
            _ => query = Some(arg),
        }
    }
    let data_dir = match data_dir {
        Some(dir) => dir,
        None => std::env::temp_dir().join(format!("torchsnap-headless-{}", std::process::id())),
    };
    std::fs::create_dir_all(&data_dir).context("create the data directory")?;

    // The runtime outlives everything below; core code reaches it
    // through `runtime::handle()`.
    let tokio_runtime = tokio::runtime::Runtime::new().context("start the tokio runtime")?;
    runtime::init(tokio_runtime.handle().clone());

    let services: Arc<dyn HostServices> = Arc::new(HeadlessServices);
    let dirs = headless_dirs(&data_dir);

    // Settings: the same `settings.json` the Tauri build uses, with the
    // defaults the app writes at start-up.
    let settings: Arc<dyn SettingsStore> = Arc::new(FileSettingsStore::open(
        data_dir.join("settings.json"),
        Durability::Synced,
    )?);
    SettingsInit::from_store(&settings, "")
        .ensure(GlobalShortcut::KEY, "CmdOrCtrl+Shift+Space")
        .ensure("control_channel.enabled", serve)
        .ensure("frecency.enabled", true)
        .ensure("website_metadata.cache_ttl_days", 30)
        .apply(&settings, "");
    let notifier = Arc::new(SettingsNotifier::new());

    let frecency = Arc::new(FrecencyStore::open(
        &data_dir,
        &notifier,
        settings.as_ref(),
    )?);
    let recurring_work = torchsnap_base::recurring::RecurringWork::system();
    frecency.start_age_sweep(&recurring_work);
    let metadata_service = Arc::new(WebsiteMetadataService::new(
        dirs.app_cache_dir.join("website-metadata"),
        &notifier,
        30,
    )?);
    metadata_service.start_retention(&recurring_work);

    let icon_cache = Arc::new(IconCache::new(dirs.app_cache_dir.join("icons")));
    let mut host = GadgetHost::new(Arc::clone(&settings), Arc::clone(&frecency), services);
    let context = ProvisioningContext {
        paths: Arc::new(dirs.platform_paths()),
        dirs: Arc::new(dirs),
        store: Arc::clone(&settings),
        frecency,
        icon_cache,
        metadata_service,
        migration_limit: torchsnap_gadget_host::MIGRATION_TIMEOUT,
        command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
            std::env::temp_dir(),
        ),
    };
    gadget_loader::register_builtin_gadgets(
        &mut host,
        &context,
        NoDesktop,
        NoDesktop,
        Arc::new(NoDesktop),
    );
    let mut sources = GadgetSources::new();
    let loaded = gadget_loader::load_wasm_gadgets(
        &mut host,
        &Collector::new(false).log(),
        &mut sources,
        &data_dir,
        None,
        &context,
        torchsnap_gadget_runtime::runtime::Compiler::bundled(),
    )?;
    host.initialize_and_start();
    let host = Arc::new(host);
    host.start_gadgets();
    host.start_shortcut_reactor();
    spawn_settings_dispatch(&settings, Arc::clone(&notifier), Arc::clone(&host));
    eprintln!(
        "{loaded} WASM gadgets loaded, data directory {}",
        data_dir.display()
    );

    let launcher = Arc::new(HeadlessControl {
        host: Arc::clone(&host),
        socket: data_dir.join("control.sock"),
        visible: AtomicBool::new(false),
        last: Mutex::new(empty_snapshot("")),
    });
    control::start_control_server_reactor(launcher.clone(), &notifier, &settings);

    if let Some(text) = query {
        // `enable()` of the gadgets runs in the background; the app
        // launcher has no catalog until its first scan finishes.
        std::thread::sleep(std::time::Duration::from_secs(3));
        let results = launcher.run_query(&text);
        println!("{}", json!({ "query": text, "results": results.len() }));
        for entry in results.iter().take(10) {
            println!("{:>20}  {}", entry.source, entry.title);
        }
    }
    if serve {
        eprintln!("serving {}", launcher.socket.display());
        loop {
            std::thread::park();
        }
    }
    host.disable_all();
    Ok(())
}
