// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's launcher over a running host that holds the built-in
//! gadgets and, when asked, the gadgets built as WASM, on the services of a
//! given platform.
//!
//! The docs gallery asks it for the rows and views the gadgets answer a
//! query with, so the pictures of those come from the gadgets and the
//! host rather than from text written into a scene. It registers the
//! gadgets as `core::start` does, over the discoveries and icons of the
//! platform it is given. What a [`Setup`] adds to that is only what a
//! picture needs from outside the process: the pages the website metadata
//! service fetches, settings written before the gadgets start and a history
//! for the clipboard gadget to start with.

#![expect(
    clippy::disallowed_types,
    reason = "builds a core host with the built-in gadgets, which only adapters and test support may name"
)]

use std::any::Any;
use std::sync::Arc;

use anyhow::Context as _;
use torchsnap_base::app_dirs::AppDirs;
use torchsnap_base::settings::notifier::SettingsNotifier;
use torchsnap_builtin_gadgets::clipboard::{ClipboardGadget, SeededEntry};
use torchsnap_gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::host::HostServices;
use torchsnap_gadget_services::images::icons::IconCache;
use torchsnap_gadget_services::network::website_metadata::WebsiteMetadataService;
use torchsnap_platform::Platform;

use super::local_services::Site;
use super::wasm_gadgets::{self, WasmGadget};
use crate::adapters::clipboard::PlatformClipboard;
use crate::adapters::discovery::{PlatformApps, PlatformPanes};
use crate::adapters::host_services::{GpuiHostServices, HotkeyHandlers};
use crate::adapters::launcher::CoreLauncher;
use crate::adapters::system::{PlatformAppLookup, PlatformSystemActions};
use crate::bridge::main_thread::{MainThread, Recorder};

/// How long [`BuiltinLauncher::wait_until_view_opens`] waits.
const VIEW_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Which of the built-in gadgets run.
pub enum Native {
    /// All of them, as the app registers them.
    All,
    /// Only the clipboard gadget, over a history that was written before it
    /// starts. It watches the clipboard of the platform it is given.
    SeededClipboard(Vec<SeededEntry>),
    /// No built-in gadget, so no row of one shows beside the rows and views
    /// of the gadgets built as WASM.
    None,
}

/// What a launcher runs and what it runs over.
pub struct Setup {
    pub native: Native,
    /// Gadgets built as WASM, registered after the built-in ones.
    pub wasm: Vec<WasmGadget>,
    /// The websites the metadata service finds. Without a site it fetches
    /// from the internet, as the app does.
    pub site: Option<Arc<Site>>,
    /// Settings written before the gadgets read theirs, by key.
    pub settings: Vec<(&'static str, serde_json::Value)>,
    /// What the picture's services need to keep running for as long as the
    /// launcher does, such as a server the gadgets talk to.
    pub services: Vec<Box<dyn Any + Send + Sync>>,
}

impl Setup {
    /// The built-in gadgets and nothing else.
    pub fn native() -> Self {
        Self {
            native: Native::All,
            wasm: Vec::new(),
            site: None,
            settings: Vec::new(),
            services: Vec::new(),
        }
    }
}

/// A launcher over the built-in gadgets, and what keeps them running.
pub struct BuiltinLauncher {
    launcher: Arc<CoreLauncher>,
    /// The databases of the gadgets and the icon files they wrote, which
    /// the launcher's rows name. They go with the launcher.
    _workspace: tempfile::TempDir,
    /// The host's jobs on the main thread fail once the receiver of the
    /// recording is gone.
    _main_thread: Recorder,
    /// The servers the gadgets talk to.
    _services: Vec<Box<dyn Any + Send + Sync>>,
}

impl BuiltinLauncher {
    /// The directory the gadgets keep their homes in: `gadget-home/<id>/`
    /// holds a gadget's database.
    pub fn workspace(&self) -> &std::path::Path {
        self._workspace.path()
    }

    /// Waits until `view` of `gadget` opens. A gadget that starts on a
    /// thread of its own has its view only once it has started, and the
    /// catalog entry that leads to the view is there before that, so a row
    /// of the gadget does not say the view opens.
    #[expect(
        clippy::disallowed_methods,
        reason = "waits for a gadget that starts on a thread of its own, bounded by VIEW_TIMEOUT"
    )]
    pub fn wait_until_view_opens(&self, gadget: &str, view: &str) -> Result<(), String> {
        use crate::ports::launcher::{LauncherPort as _, OpenView};
        let started = std::time::Instant::now();
        loop {
            let request = OpenView {
                view: view.to_owned(),
                surface: torchsnap_gadget_ui::Surface::Launcher,
                argument: None,
                query: String::new(),
                stamp: None,
                rebuild: false,
                remembered: None,
            };
            match self.launcher.open_view(
                &crate::test_support::ids::gid(gadget),
                request,
                Box::new(|_| {}),
            ) {
                Ok(session) => {
                    self.launcher.close(&session);
                    return Ok(());
                }
                Err(refused) if started.elapsed() > VIEW_TIMEOUT => {
                    return Err(format!(
                        "the view {view} of {gadget} did not open within {VIEW_TIMEOUT:?}: {refused:?}"
                    ));
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
    }

    /// The launcher port over the gadgets.
    pub fn launcher(&self) -> Arc<dyn crate::ports::launcher::LauncherPort> {
        Arc::clone(&self.launcher) as _
    }

    /// Registers and starts the built-in gadgets over `platform`. The
    /// gadgets discover and draw their icons on threads of their own, so
    /// their rows are complete only some time after this returns.
    pub fn start(platform: Platform) -> anyhow::Result<Self> {
        Self::start_with(platform, Setup::native())
    }

    /// Like [`BuiltinLauncher::start`] over what `setup` says.
    pub fn start_with(platform: Platform, setup: Setup) -> anyhow::Result<Self> {
        let Setup {
            native,
            wasm,
            site,
            settings,
            services: kept_services,
        } = setup;
        let workspace = tempfile::tempdir().context("make a workspace for the gadgets")?;
        let dir = workspace.path();
        let store = crate::adapters::core::open_settings(dir).context("open the settings store")?;
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency = Arc::new(
            FrecencyStore::open(dir, &notifier, store.as_ref())
                .context("open the frecency store")?,
        );
        let mut metadata = WebsiteMetadataService::new(dir.join("website-metadata"), &notifier, 30)
            .context("start the website metadata service")?;
        if let Some(site) = site {
            metadata = metadata.with_url_builder(move |domain, path| site.url_for(domain, path));
        }
        let metadata = Arc::new(metadata);
        let (main_thread, recorder) = MainThread::recording();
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
        let system_actions = Arc::new(PlatformSystemActions::new(&platform));
        let app_lookup = Arc::new(PlatformAppLookup::new(
            Arc::clone(&platform.applications),
            Arc::clone(&platform.icons),
        ));
        let services: Arc<dyn HostServices> = Arc::new(GpuiHostServices::new(
            main_thread,
            platform,
            Arc::new(HotkeyHandlers::default()),
            crate::interaction::InteractionCounter::default(),
        ));
        let icon_cache = Arc::new(IconCache::new(dir.join("icons")).with_app_lookup(app_lookup));
        let dirs = AppDirs {
            home_dir: dir.into(),
            config_dir: dir.into(),
            data_dir: dir.into(),
            app_config_dir: dir.into(),
            app_data_dir: dir.into(),
            app_cache_dir: dir.into(),
            log_dir: dir.into(),
        };
        let context = ProvisioningContext {
            paths: Arc::new(dirs.platform_paths()),
            dirs: Arc::new(dirs),
            store: Arc::clone(&store),
            frecency: Arc::clone(&frecency),
            icon_cache: Arc::clone(&icon_cache),
            metadata_service: Arc::clone(&metadata),
            migration_limit: torchsnap_gadget_host::MIGRATION_TIMEOUT,
            command_profile: torchsnap_gadget_services::caps::CommandProfile::macos(
                std::env::temp_dir(),
            ),
        };
        for (key, value) in settings {
            store.set(key, value);
        }
        let mut host = GadgetHost::new(Arc::clone(&store), frecency, Arc::clone(&services));
        match native {
            Native::All => torchsnap_gadget_host::gadget_loader::register_builtin_gadgets(
                &mut host,
                &context,
                app_discovery,
                settings_discovery,
                clipboard,
                system_actions,
            ),
            Native::SeededClipboard(entries) => host
                .register_with_caps::<ClipboardGadget, _>(
                    torchsnap_builtin_gadgets::clipboard::gadget_id(),
                    ClipboardGadget::cap_requests(),
                    &context,
                    None,
                    |caps| Ok(ClipboardGadget::seeded(caps, clipboard, entries)),
                    GadgetSourceKind::Builtin,
                )
                .context("register the clipboard gadget over its seeded history")?,
            Native::None => {}
        }
        let mut source_registry =
            torchsnap_gadget_services::gadget_source::source_registry::GadgetSources::new();
        if !wasm.is_empty() {
            let runtime = torchsnap_gadget_runtime::runtime::WasmRuntime::new(
                torchsnap_gadget_runtime::runtime::Compiler::InProcess,
            )
            .context("create the WASM runtime")?;
            for gadget in &wasm {
                wasm_gadgets::register(
                    &mut host,
                    &context,
                    &runtime,
                    &mut source_registry,
                    dir,
                    gadget,
                )?;
            }
        }
        host.initialize_and_start();
        let host = Arc::new(host);
        host.start_gadgets();
        let launcher = Arc::new(CoreLauncher::new(
            host,
            metadata.favicon_store(),
            icon_cache,
            Arc::new(source_registry),
        ));
        Ok(Self {
            launcher,
            _workspace: workspace,
            _main_thread: recorder,
            _services: kept_services,
        })
    }
}

#[cfg(test)]
#[path = "builtin_launcher_tests.rs"]
mod tests;
