// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Clipboard Manager Gadget
//
// Catalog gadget that monitors the system clipboard, stores
// history across all content formats, and lets users browse
// and paste previous entries in a launcher view.
//
// Module layout:
//   formats  - a capture and the bytes the history stores for it
//   preview  - bounded previews of stored images, on the image pool
//   schema   - database migrations, serialized types, constants
//   storage  - SharedState (SQL + file storage)
//   view     - the history view with its detail pane
//   watcher  - what a clipboard change becomes in the history
//
// Lifecycle:
//   The host manages enable/disable. On enable(), the gadget
//   opens its database, starts the clipboard watcher and registers
//   the retention cleanup with the recurring work service. When the
//   system clipboard cannot be watched, enable() fails. On
//   disable(), both are stopped.
//   The host calls setting_changed() for runtime updates to
//   retention_days and bring_to_front_on_paste.
// =========================================================

mod formats;
mod preview;
mod schema;
mod search;
#[cfg(any(test, feature = "test-support"))]
mod seeded;
mod settings_page;
mod storage;
#[cfg(test)]
mod test_rig;
mod view;
mod watcher;

pub use settings_page::{declared_page as declared_settings_page, statistics_block};

#[cfg(feature = "test-support")]
pub use seeded::SeededEntry;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use torchsnap_base::recurring::RecurringRun;
use torchsnap_base::recurring::RecurringWork;
use torchsnap_gadget_services::host_api::entry_icon::EntryIcon;
use torchsnap_gadget_services::host_api::user_stamp::UserStamp;
use torchsnap_ui_kit::Actions;

use anyhow::{Context, Result};
use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_ui::View;

use crate::ports::clipboard::SystemClipboard;
use torchsnap_base::settings::SettingsInit;
use torchsnap_gadget_services::caps::{CapRequest, ProvisionedCaps};
use torchsnap_gadget_services::host_api::clipboard::WatchHandle;
use torchsnap_gadget_services::host_api::commands::types::{CatalogEntry, NativeOutcome};
use torchsnap_gadget_services::host_api::views::{ErasedUi, ViewHost};

use self::schema::PLUGIN_ID;
use self::storage::SharedState;
use self::view::{ClipboardViews, HistoryMsg, HistoryView, PreviewBook, StateCell};

use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, Search, SettingsActionReply};

/// How often the retention cleanup runs to delete expired entries.
/// Chosen to be infrequent enough to be negligible, but frequent enough
/// that disk usage doesn't grow unbounded.
const RETENTION_CLEANUP_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// What runs between `enable()` and `disable()`.
struct Running {
    watch: WatchHandle,
    retention: RecurringRun,
}

// =========================================================
// ClipboardGadget
// =========================================================

pub struct ClipboardGadget {
    caps: Arc<ProvisionedCaps>,
    clipboard: Arc<dyn SystemClipboard>,

    /// Shared state (DB + file storage). Initialized in `enable()`,
    /// cleared in `disable()`. The history view reads the same cell.
    state: StateCell,

    /// The history view's host. The host reads `ui()` once, before the
    /// first `enable()`, so it is built with the gadget.
    views: Arc<ViewHost<HistoryView>>,

    /// The ready previews the views keep, which go with the entries.
    previews: Arc<PreviewBook>,

    /// The watch and the retention cleanup. Set in `enable()`, taken out
    /// in `disable()`.
    running: Mutex<Option<Running>>,

    /// The service that runs the retention cleanup.
    work: RecurringWork,

    /// Current retention days value. Updated by the host via
    /// `setting_changed("retention_days", ...)`. Read by the
    /// retention cleanup on every run.
    retention_days: Arc<AtomicU32>,

    /// Whether to bump pasted entries to the top of history.
    /// Updated by the host via `setting_changed("bring_to_front_on_paste", ...)`.
    bring_to_front: Arc<AtomicBool>,

    /// The history `enable()` writes before the gadget runs, which a
    /// seeded gadget has and the gadget of the app does not.
    #[cfg(any(test, feature = "test-support"))]
    seed: Vec<seeded::SeededEntry>,
}

impl ClipboardGadget {
    pub fn cap_requests() -> Vec<CapRequest> {
        vec![CapRequest::Settings, CapRequest::PathResolver]
    }

    pub fn new(caps: Arc<ProvisionedCaps>, clipboard: Arc<dyn SystemClipboard>) -> Self {
        let state: StateCell = Arc::default();
        let bring_to_front = Arc::new(AtomicBool::new(true));
        let previews = Arc::new(PreviewBook::default());
        let views = ClipboardViews::host(
            Arc::clone(&state),
            Arc::clone(&bring_to_front),
            Arc::clone(&clipboard),
            preview::Previews::system(),
            Arc::clone(&previews),
        );
        Self {
            caps,
            clipboard,
            state,
            views,
            previews,
            running: Mutex::new(None),
            work: RecurringWork::system(),
            retention_days: Arc::new(AtomicU32::new(30)),
            bring_to_front,
            #[cfg(any(test, feature = "test-support"))]
            seed: Vec::new(),
        }
    }

    /// The state `enable()` opened. A settings page request can arrive
    /// before `enable()` finishes or after `disable()`, so its absence is
    /// an error for the caller, not a bug.
    fn state(&self) -> Result<Arc<SharedState>> {
        self.state
            .lock()
            .expect("state not poisoned")
            .clone()
            .context("clipboard gadget is not enabled")
    }
}

/// The stored `retention_days` setting as a day count. The settings
/// slider offers 1 to 365, but the store accepts any number: below one
/// day counts as one day, and values beyond `u32` saturate instead of
/// wrapping around to zero.
fn retention_days_from(days: u64) -> u32 {
    u32::try_from(days).unwrap_or(u32::MAX).max(1)
}

/// End the watch and the retention cleanup. The end of the watch waits for
/// a change that is being stored, so it happens outside the lock.
fn stop_watcher(running: &Mutex<Option<Running>>) {
    let stopped = running.lock().expect("running not poisoned").take();
    if let Some(Running { watch, retention }) = stopped {
        drop(watch);
        drop(retention);
    }
}

/// Register the retention cleanup: every `RETENTION_CLEANUP_INTERVAL` on
/// the gadget's slot, and once soon after the start. Reads the current
/// `retention_days` from the shared atomic on every run.
fn schedule_retention(
    work: &RecurringWork,
    state: Arc<SharedState>,
    retention_days: Arc<AtomicU32>,
) -> RecurringRun {
    work.register_host_job(
        "clipboard-retention",
        RETENTION_CLEANUP_INTERVAL,
        move || delete_expired(&state, &retention_days),
    )
}

fn delete_expired(state: &SharedState, retention_days: &AtomicU32) {
    if let Err(e) = state.delete_expired_entries(retention_days.load(Ordering::Relaxed)) {
        log::warn!("clipboard: retention cleanup failed: {e:#}");
    }
}

/// The settings the gadget stores at its first start, added to `settings`
/// where a key is missing.
pub fn default_settings(settings: SettingsInit) -> SettingsInit {
    settings
        .ensure("retention_days", 30)
        .ensure("bring_to_front_on_paste", true)
        .ensure("shortcut.open-clipboard", "CmdOrCtrl+Shift+V")
}

// =========================================================
// Gadget Implementation
// =========================================================

/// The id the host registers the gadget under.
pub fn gadget_id() -> &'static GadgetId {
    &schema::ID
}

/// How Settings presents this gadget.
pub fn metadata() -> torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
    torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata {
        id: PLUGIN_ID,
        label: "Clipboard",
        description: "Clipboard history with search and paste",
        icon: "heroicons:clipboard-document-list",
    }
}

#[cfg(test)]
mod metadata_tests;

impl Gadget for ClipboardGadget {
    fn id(&self) -> &GadgetId {
        &schema::ID
    }

    fn initialize_settings(&self, settings: SettingsInit) -> SettingsInit {
        default_settings(settings)
    }

    fn shortcuts(
        &self,
    ) -> Vec<torchsnap_gadget_services::host_api::gadget_contract::GadgetShortcut> {
        vec![
            torchsnap_gadget_services::host_api::gadget_contract::GadgetShortcut {
                id: "open-clipboard".into(),
                label: "Open Clipboard History".into(),
                default_shortcut: "CmdOrCtrl+Shift+V".into(),
                settings_key: "shortcut.open-clipboard".into(),
            },
        ]
    }

    fn settings_page(&self) -> Option<torchsnap_base::settings::page::SettingsPage> {
        Some(settings_page::page())
    }

    fn handle_shortcut(
        &self,
        _shortcut_id: &str,
        _stamp: Option<UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        Ok(NativeOutcome::open_view(HistoryView::NAME))
    }

    fn ui(&self) -> Option<Arc<dyn ErasedUi>> {
        Some(Arc::clone(&self.views) as Arc<dyn ErasedUi>)
    }

    fn enable(&self) -> anyhow::Result<()> {
        // Resolve the gadget data directory from the path resolver cap.
        let data_dir = self
            .caps
            .path_resolver()
            .resolve("gadget-data")
            .expect("gadget-data is a recognized path variable")
            .to_path_buf();

        let shared = Arc::new(SharedState::open(&data_dir)?);

        #[cfg(any(test, feature = "test-support"))]
        seeded::plant(&shared, &self.seed).context("write the seeded history")?;

        // A gadget that cannot watch the clipboard records nothing, so it
        // fails to start. The watch comes before the state is kept, so a
        // failure leaves nothing behind.
        let watch = {
            let state = Arc::clone(&shared);
            let views = Arc::clone(&self.views);
            self.clipboard
                .watch(Box::new(move |change| {
                    watcher::record_change(change, &state, &views);
                }))
                .context("start the clipboard watcher")?
        };

        *self.state.lock().expect("state not poisoned") = Some(Arc::clone(&shared));

        // Read initial values for settings managed via setting_changed.
        let settings = self.caps.settings();
        let retention = settings
            .get::<u64>("retention_days")
            .map_or(30, retention_days_from);
        self.retention_days.store(retention, Ordering::Relaxed);

        let bring_to_front: bool = settings.get("bring_to_front_on_paste").unwrap_or(true);
        self.bring_to_front.store(bring_to_front, Ordering::Relaxed);

        let retention = schedule_retention(&self.work, shared, Arc::clone(&self.retention_days));
        *self.running.lock().expect("running not poisoned") = Some(Running { watch, retention });
        Ok(())
    }

    fn disable(&self) {
        stop_watcher(&self.running);

        // Drop the host's reference to the database and file storage.
        // Operations already running hold their own `Arc` and finish;
        // the database closes when the last one does.
        self.state.lock().expect("state not poisoned").take();
        self.previews.forget_all();
    }

    fn setting_changed(&self, key: &str, value: serde_json::Value) {
        match key {
            "retention_days" => {
                if let Some(days) = value.as_u64() {
                    self.retention_days
                        .store(retention_days_from(days), Ordering::Relaxed);
                    // A shorter retention takes effect at once instead of at
                    // the next slot.
                    if let Ok(state) = self.state() {
                        delete_expired(&state, &self.retention_days);
                    }
                }
            }
            "bring_to_front_on_paste" => {
                if let Some(v) = value.as_bool() {
                    self.bring_to_front.store(v, Ordering::Relaxed);
                }
            }
            _ => {}
        }
    }

    /// The statistics block of the settings page: its facts as rows.
    fn stats(&self, item: &str) -> Result<torchsnap_gadget_ui::wire::TreeJson> {
        match item {
            "stats" => {
                let facts = settings_page::stats_facts(&self.state()?.stats()?);
                let tree = settings_page::stats_block(facts);
                let wire = serde_json::to_string(&tree).context("write the statistics tree")?;
                Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(wire))
            }
            other => anyhow::bail!("the clipboard settings page has no statistics \"{other}\""),
        }
    }

    /// Clearing the history from the settings page, which reloads every
    /// open history.
    fn settings_action(
        &self,
        item: &str,
        _stamp: Option<UserStamp>,
    ) -> Result<SettingsActionReply> {
        match item {
            "clear-history" => {
                self.state()?.clear_all()?;
                self.previews.forget_all();
                self.views.notify_all(&HistoryMsg::HistoryChanged);
                Ok(SettingsActionReply::default())
            }
            other => anyhow::bail!("the clipboard settings page has no action \"{other}\""),
        }
    }
}

/// The command of the gadget's one catalog entry, which switches the
/// launcher to the history view.
const SHOW_HISTORY: &str = "show-history";

// One row and one command string, written out: the clipboard history is the
// last native gadget, so no layer types commands or builds catalogs for it
// (header of this crate's `lib.rs`).
impl Search for ClipboardGadget {
    fn entries(&self) -> Arc<[CatalogEntry]> {
        Arc::from([CatalogEntry {
            id: "clipboard-history".into(),
            title: "Clipboard History".into(),
            subtitle: Some("Browse and paste from clipboard history".into()),
            icon: Some(EntryIcon::Hero("clipboard-document-list".into())),
            keywords: vec![
                "clipboard".into(),
                "paste".into(),
                "history".into(),
                "copy".into(),
            ],
            actions: Actions::new().primary("Open", SHOW_HISTORY.to_owned()),
        }])
    }

    fn execute(&self, command: &str, _stamp: Option<UserStamp>) -> Result<NativeOutcome> {
        match command {
            SHOW_HISTORY => Ok(NativeOutcome::open_view(HistoryView::NAME)),
            other => anyhow::bail!("the clipboard gadget has no command \"{other}\""),
        }
    }
}

#[cfg(test)]
mod tests;
