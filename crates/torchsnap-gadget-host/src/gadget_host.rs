// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// The gadget host: what it holds, how it is built and how gadgets get in
// =========================================================

use crate::LoadFailure;
use crate::ProvisioningContext;
use crate::lifecycle::{BundledDevIds, GadgetSlot, SlotChange, SlotLinks, build_slot};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use torchsnap_gadget_services::clipboard_watch::ClipboardWatchService;

use anyhow::Context as _;
use tokio::sync::{mpsc, watch};

use torchsnap_base::console::{Collector, Log};
use torchsnap_base::settings::keys::{GlobalShortcut, SettingKey as _};
use torchsnap_base::settings::{
    SettingsInit, SettingsStore, enabled_key, gadget_key_prefix, gadget_setting_key,
};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_runtime::gadget_notes::GadgetNotes;
use torchsnap_gadget_runtime::runtime::clock::SystemClock;
use torchsnap_gadget_services::gadget_source::source::GadgetSourceKind;
use torchsnap_gadget_services::host_api::frecency::FrecencyStore;
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, HostLinks};
use torchsnap_gadget_services::host_api::gadget_status::{GadgetStatus, GadgetStatusStore};
use torchsnap_gadget_services::host_api::host::{ShellServices, SystemServices};
use torchsnap_gadget_services::host_api::shortcuts::Shortcut;

use crate::search::EntryStore;
use crate::search::InlineState;
use crate::search::RefreshHub;
use crate::shortcuts::ShortcutProblems;

// =========================================================
// GadgetHost
// =========================================================

pub struct GadgetHost {
    pub(crate) slots: Vec<GadgetSlot>,
    pub(crate) store: Arc<dyn SettingsStore>,
    pub(crate) frecency: Arc<FrecencyStore>,
    /// The calls into the operating system that the capabilities of a
    /// gadget use.
    pub(crate) system: Arc<dyn SystemServices>,
    /// The app around the gadgets. The effects of their calls go there, as
    /// do the capabilities that need a window.
    pub(crate) shell: Arc<dyn ShellServices>,
    /// The one watch of the clipboard that the gadgets share.
    pub(crate) clipboard_watch: Arc<ClipboardWatchService>,
    pub(crate) entry_store: EntryStore,

    pub(crate) watched_keys: HashSet<String>,
    pub(crate) shortcut_signal_tx: mpsc::Sender<()>,
    pub(crate) shortcut_signal_rx: std::sync::Mutex<Option<mpsc::Receiver<()>>>,
    /// Where the crash hooks ask for a restart, taken by
    /// [`Self::start_gadgets`].
    restart_tx: mpsc::UnboundedSender<GadgetId>,
    pub(crate) restart_rx: std::sync::Mutex<Option<mpsc::UnboundedReceiver<GadgetId>>>,
    pub(crate) shortcut_problems: ShortcutProblems,
    /// The shortcuts of the last registration the host answered, by
    /// settings key. After a registration the host did not answer, it is
    /// what decides which keys kept their state.
    pub(crate) last_registered: std::sync::Mutex<BTreeMap<String, Shortcut>>,
    /// What is wrong with each gadget, as Settings and the launcher
    /// notice show it.
    pub(crate) status: Arc<GadgetStatusStore>,
    /// The search on screen and when a gadget may refresh its part of it.
    pub(crate) refresh: Arc<RefreshHub>,
    /// Which gadget's inline view the launcher shows.
    pub(crate) inline: std::sync::Mutex<InlineState>,
    /// The serial of the next inline view sent. It only grows, across
    /// searches, so a serial names one showing for the life of the host.
    pub(crate) next_inline_serial: std::sync::atomic::AtomicU64,
    /// Orders the search calls of one generation by when the host made
    /// them, a refresh after the keystroke search it refreshes.
    pub(crate) next_search_sequence: AtomicU64,
    /// What the host tells the user about gadgets it refused something of.
    pub(crate) notes: GadgetNotes,
    /// The ids of `gadgets/bundled.toml` a debug build reads: a development
    /// gadget with one of them counts as bundled.
    bundled_dev_ids: BundledDevIds,
    /// The display names of the gadgets that ship with the app, as the
    /// loader reserved them, also those of a bundled gadget that failed
    /// to load.
    bundled_names: Vec<torchsnap_gadget_services::host_api::gadget_name::ProtectedName>,
    /// The ids of the gadgets the user can't turn off.
    always_on: Vec<GadgetId>,
    load_failures: Vec<LoadFailure>,
    /// Where the host's own records go. Off until the app hands in
    /// the collector's handle with `set_console`.
    pub(crate) console: Log,
}

impl GadgetHost {
    pub fn new(
        store: Arc<dyn SettingsStore>,
        frecency: Arc<FrecencyStore>,
        system: Arc<dyn SystemServices>,
        shell: Arc<dyn ShellServices>,
    ) -> Self {
        let (tx, rx) = mpsc::channel(1);
        let (restart_tx, restart_rx) = mpsc::unbounded_channel();
        Self {
            restart_tx,
            restart_rx: std::sync::Mutex::new(Some(restart_rx)),
            slots: Vec::new(),
            store,
            frecency,
            clipboard_watch: ClipboardWatchService::new(Arc::clone(&system)),
            system,
            shell,
            entry_store: EntryStore::new(),
            watched_keys: HashSet::new(),
            shortcut_signal_tx: tx,
            shortcut_signal_rx: std::sync::Mutex::new(Some(rx)),
            shortcut_problems: ShortcutProblems::default(),
            last_registered: std::sync::Mutex::default(),
            status: Arc::default(),
            refresh: RefreshHub::new(),
            inline: std::sync::Mutex::default(),
            next_inline_serial: std::sync::atomic::AtomicU64::new(1),
            next_search_sequence: AtomicU64::new(0),
            notes: GadgetNotes::new(Arc::new(
                torchsnap_gadget_runtime::runtime::clock::SystemClock,
            )),
            bundled_dev_ids: BundledDevIds::default(),
            bundled_names: Vec::new(),
            always_on: Vec::new(),
            load_failures: Vec::new(),
            console: Collector::new(false).log(),
        }
    }

    /// The handle of the process's collector the host writes its records
    /// through.
    pub fn console(&self) -> &Log {
        &self.console
    }

    // =========================================================
    // Bundled gadgets
    // =========================================================

    /// The ids of the development gadgets that ship with the app. A gadget
    /// of the development root counts as bundled when its id is listed.
    pub fn set_bundled_dev_ids(&self, ids: Vec<GadgetId>) {
        *self
            .bundled_dev_ids
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = ids;
    }

    /// Keep the display names the loader reserved for the bundled gadgets,
    /// so the install review refuses them too.
    pub fn set_bundled_names(
        &mut self,
        names: Vec<torchsnap_gadget_services::host_api::gadget_name::ProtectedName>,
    ) {
        self.bundled_names = names;
    }

    /// The display names reserved for the bundled gadgets, whether or not
    /// each loaded.
    pub fn bundled_names(
        &self,
    ) -> &[torchsnap_gadget_services::host_api::gadget_name::ProtectedName] {
        &self.bundled_names
    }

    /// Name the gadgets the user can't turn off.
    /// [`Self::initialize`] switches each one on, also when the
    /// stored switch is off.
    pub fn set_always_on(&mut self, ids: Vec<GadgetId>) {
        self.always_on = ids;
    }

    /// Whether the user can't turn the gadget `gadget_id` off.
    pub fn is_always_on(&self, gadget_id: &GadgetId) -> bool {
        self.always_on.contains(gadget_id)
    }

    #[cfg(test)]
    pub fn bundled_dev_ids(&self) -> Vec<GadgetId> {
        self.bundled_dev_ids
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Write the host's records through `console`, the handle of the
    /// process's collector. Call it before the first registration, as a
    /// gadget's slot takes the handle the host has then.
    pub fn set_console(&mut self, console: Log) {
        self.console = console;
    }

    /// Register a gadget via the factory pattern. The host builds
    /// `ProvisionedCaps` from the declared `requests` and the gadget's
    /// [`HostLinks`] back to the host, then calls the `factory` closure
    /// with both to construct the gadget. A failing factory registers
    /// nothing and returns its error.
    ///
    /// `source_path` is the gadget's archive/source root.
    pub fn register_with_caps<G, F>(
        &mut self,
        gadget_id: &GadgetId,
        requests: Vec<torchsnap_gadget_services::caps::CapRequest>,
        ctx: &ProvisioningContext,
        source_path: Option<&std::path::Path>,
        factory: F,
        source_kind: GadgetSourceKind,
    ) -> anyhow::Result<()>
    where
        G: Gadget + 'static,
        F: FnOnce(
            Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
            HostLinks,
        ) -> anyhow::Result<G>,
    {
        let slot = build_slot(
            gadget_id,
            source_kind,
            self.slot_links(),
            self.console.clone(),
            |links| {
                let caps = self
                    .build_provisioned_caps(gadget_id, &requests, ctx, source_path, &links.notes)
                    .with_context(|| format!("provision the capabilities of `{gadget_id}`"))?;
                let gadget = factory(caps, links)
                    .context("construct the gadget")
                    .with_context(|| format!("build the slot of `{gadget_id}`"))?;
                Ok(Arc::new(gadget) as Arc<dyn Gadget>)
            },
        )?;
        self.slots.push(slot);
        Ok(())
    }

    /// Snapshot of the gadget-id → source-kind mapping. Exposed
    /// to the Gadgets settings page. The host's slot
    /// list is append-only after setup, so this snapshot is
    /// stable over the process lifetime.
    pub fn gadget_sources(&self) -> std::collections::HashMap<GadgetId, GadgetSourceKind> {
        self.slots
            .iter()
            .map(|slot| (slot.gadget.id().clone(), slot.source_kind))
            .collect()
    }

    // =========================================================
    // Initialization
    // =========================================================

    /// Write the settings defaults, read each gadget's switch and
    /// register the shortcuts. [`Self::start_gadgets`] starts the gadgets
    /// and [`Self::start_shortcut_reactor`] spawns the reactor, once the
    /// host is in its `Arc`.
    ///
    /// Must be called exactly once after all gadgets are registered
    /// and before the host goes into its `Arc`.
    pub fn initialize(&mut self) {
        // -------------------------------------------------------
        // Phase 1: Initialize gadget settings defaults (synchronous)
        // -------------------------------------------------------
        for slot in &self.slots {
            let id = slot.gadget.id();
            let prefix = gadget_key_prefix(id);
            let current = SettingsInit::from_store(&self.store, &prefix);
            let initialized = slot.gadget.initialize_settings(current);
            initialized.apply(&self.store, &prefix);

            // The host-managed switch is on where no value exists, and
            // for a gadget the user can't turn off also where the settings
            // file holds it as off.
            let switch = enabled_key(id);
            if self.is_always_on(id) || self.store.get(&switch).is_none() {
                self.store.set(&switch, serde_json::Value::Bool(true));
            }

            // Read the current enabled state and apply to the slot.
            let enabled = self
                .store
                .get(&switch)
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            slot.enabled.store(enabled, Ordering::Relaxed);
        }

        // -------------------------------------------------------
        // Collect watched keys for reactive re-registration
        // -------------------------------------------------------
        self.watched_keys.insert(GlobalShortcut::KEY.to_string());

        let mut keys_to_watch = Vec::new();
        for slot in &self.slots {
            let id = slot.gadget.id();

            // Watch the host-managed enabled key for shortcut reactor.
            keys_to_watch.push(enabled_key(id));

            // Watch shortcut keys so the reactor re-registers when
            // a user changes a shortcut binding.
            for s in slot.gadget.shortcuts() {
                keys_to_watch.push(gadget_setting_key(id, &s.settings_key));
            }
        }
        self.watched_keys.extend(keys_to_watch);

        // -------------------------------------------------------
        // Register initial shortcuts
        // -------------------------------------------------------
        self.register_all_shortcuts();
    }

    /// What is wrong with each gadget, now and after every change, for
    /// the Settings gadget pages and the launcher notice. A gadget with
    /// nothing to say has no record. The subscribers are also woken when a
    /// gadget starts or stops, which decides who owns a prefix.
    pub fn status(&self) -> watch::Receiver<BTreeMap<GadgetId, GadgetStatus>> {
        self.status.subscribe()
    }

    /// Start the gadgets whose switch is on, in parallel and in the
    /// background. Call once after `initialize`, when the host
    /// is in its `Arc`.
    ///
    /// Each gadget's `enable()` runs on a blocking thread, as a change
    /// delivered through the gadget's slot: a switch-off that arrives while
    /// it runs waits for it, and the exit of the app does too. On failure
    /// the shared `enabled` flag is set to false so the host stops
    /// dispatching to the gadget, and the error is kept for Settings. The
    /// shortcuts registered by `initialize` still include a
    /// gadget that failed, so a failure asks the reactor to register them
    /// again without it.
    pub fn start_gadgets(self: &Arc<Self>) {
        self.refresh.bind(Arc::downgrade(self));
        self.listen_for_restarts();
        // The starts run in parallel and end in any order, so the places
        // are handed out here, in the order the loader listed the gadgets:
        // of two gadgets that claim one prefix, the earlier slot owns it.
        for slot in &self.slots {
            if slot.enabled.load(Ordering::Relaxed) {
                slot.reserve_launch_rank();
            }
        }
        for index in 0..self.slots.len() {
            if !self.slots[index].enabled.load(Ordering::Relaxed) {
                continue;
            }
            self.queue_change(index, SlotChange::Start, serde_json::Value::Null);
        }
    }

    /// Remember a gadget the loader skipped. The loader runs before the
    /// host is shared, so the list is final once the host starts.
    pub fn record_load_failure(&mut self, failure: LoadFailure) {
        self.load_failures.push(failure);
    }

    /// The gadgets the loader skipped, in scan order.
    pub fn load_failures(&self) -> &[LoadFailure] {
        &self.load_failures
    }

    pub(crate) fn slot_links(&self) -> SlotLinks {
        SlotLinks {
            status: Arc::clone(&self.status),
            shortcut_signal: self.shortcut_signal_tx.clone(),
            restarts: self.restart_tx.clone(),
            clock: Arc::new(SystemClock),
            bundled_dev_ids: Arc::clone(&self.bundled_dev_ids),
            refresh: Arc::clone(&self.refresh),
            effects: Arc::new(self.effects()),
        }
    }
}

#[cfg(test)]
#[path = "gadget_host_tests.rs"]
mod tests;
