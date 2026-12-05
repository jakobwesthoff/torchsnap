// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app's launcher over a running host that holds the built-in
//! gadgets, on the services of a given platform.
//!
//! The docs gallery asks it for the rows the built-in gadgets answer a
//! query with, so the pictures of those rows come from the gadgets and the
//! host rather than from text written into a scene. It registers the
//! gadgets as `core::start` does, over the discoveries and icons of the
//! platform it is given.

#![expect(
    clippy::disallowed_types,
    reason = "builds a core host with the built-in gadgets, which only adapters and test support may name"
)]

use std::sync::Arc;

use anyhow::Context as _;
use torchsnap_core::app_dirs::AppDirs;
use torchsnap_core::frecency::FrecencyStore;
use torchsnap_core::gadget_host::{GadgetHost, ProvisioningContext};
use torchsnap_core::host::HostServices;
use torchsnap_core::icons::IconCache;
use torchsnap_core::network::website_metadata::WebsiteMetadataService;
use torchsnap_core::settings::notifier::SettingsNotifier;
use torchsnap_platform::Platform;

use crate::adapters::discovery::{PlatformApps, PlatformPanes};
use crate::adapters::host_services::{GpuiHostServices, HotkeyHandlers};
use crate::adapters::launcher::CoreLauncher;
use crate::adapters::system::{PasteboardMarks, PlatformScripts};
use crate::bridge::main_thread::{MainThread, Recorder};

/// A launcher over the built-in gadgets, and what keeps them running.
pub struct BuiltinLauncher {
    launcher: Arc<CoreLauncher>,
    /// The databases of the gadgets and the icon files they wrote, which
    /// the launcher's rows name. They go with the launcher.
    _workspace: tempfile::TempDir,
    /// The host's jobs on the main thread fail once the receiver of the
    /// recording is gone.
    _main_thread: Recorder,
}

impl BuiltinLauncher {
    /// The launcher port over the gadgets.
    pub fn launcher(&self) -> Arc<dyn crate::ports::launcher::LauncherPort> {
        Arc::clone(&self.launcher) as _
    }

    /// Registers and starts the built-in gadgets over `platform`. The
    /// gadgets discover and draw their icons on threads of their own, so
    /// their rows are complete only some time after this returns.
    pub fn start(platform: Platform) -> anyhow::Result<Self> {
        let workspace = tempfile::tempdir().context("make a workspace for the gadgets")?;
        let dir = workspace.path();
        let store = crate::adapters::core::open_settings(dir).context("open the settings store")?;
        let notifier = Arc::new(SettingsNotifier::new());
        let frecency = Arc::new(
            FrecencyStore::open(dir, &notifier, store.as_ref())
                .context("open the frecency store")?,
        );
        let metadata = Arc::new(
            WebsiteMetadataService::new(dir.join("website-metadata"), &notifier, 30)
                .context("start the website metadata service")?,
        );
        let (main_thread, recorder) = MainThread::recording();
        let (events, _received) = tokio::sync::broadcast::channel(8);
        let app_discovery = PlatformApps::new(
            Arc::clone(&platform.app_discovery),
            Arc::clone(&platform.icons),
        );
        let settings_discovery = PlatformPanes::new(
            Arc::clone(&platform.settings_discovery),
            Arc::clone(&platform.icons),
        );
        let clipboard = PasteboardMarks::new(Arc::clone(&platform.clipboard));
        let scripts = Arc::new(PlatformScripts::new(Arc::clone(&platform.scripts)));
        let services: Arc<dyn HostServices> = Arc::new(GpuiHostServices::new(
            AppDirs {
                home_dir: dir.into(),
                config_dir: dir.into(),
                data_dir: dir.into(),
                app_data_dir: dir.into(),
                app_cache_dir: dir.into(),
                log_dir: dir.into(),
            },
            None,
            main_thread,
            platform,
            Arc::new(HotkeyHandlers::default()),
            events,
            crate::interaction::InteractionCounter::default(),
        ));
        let icon_cache = Arc::new(IconCache::new(dir.join("icons")));
        let context = ProvisioningContext {
            services: Arc::clone(&services),
            store: Arc::clone(&store),
            frecency: Arc::clone(&frecency),
            icon_cache: Arc::clone(&icon_cache),
            metadata_service: Arc::clone(&metadata),
            migration_limit: torchsnap_core::gadget_host::MIGRATION_TIMEOUT,
        };
        let mut host = GadgetHost::new(Arc::clone(&store), frecency);
        torchsnap_core::gadget_loader::register_builtin_gadgets(
            &mut host,
            &context,
            app_discovery,
            settings_discovery,
            clipboard,
            scripts,
        );
        host.initialize_and_start(context);
        let host = Arc::new(host);
        host.start_gadgets();
        let launcher = Arc::new(CoreLauncher::new(
            host,
            services,
            metadata.favicon_store(),
            icon_cache,
            torchsnap_core::gadget_source::source_registry::new_registry(),
        ));
        Ok(Self {
            launcher,
            _workspace: workspace,
            _main_thread: recorder,
        })
    }
}
