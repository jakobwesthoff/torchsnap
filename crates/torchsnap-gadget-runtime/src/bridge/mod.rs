// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget Bridge
//
// Host-side representation of a WASM gadget. Owns the
// gadget's full lifecycle: the first enable compiles the
// component, each enable instantiates a `WasmGadgetInstance`
// and disable drops it, so the wasmtime `Store` and all
// guest-side linear memory are reclaimed.
// Implements the native `Gadget` trait so WASM gadgets
// participate in the existing `GadgetHost` dispatch
// pipeline alongside native gadgets.
// =========================================================

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use torchsnap_gadget_manifest::GadgetId;

use anyhow::Context;
use torchsnap_gadget_ui::ViewInfo;

use torchsnap_base::settings::SettingsInit;
use torchsnap_base::settings::page::SHORTCUT_KEY_PREFIX;
use torchsnap_gadget_services::host_api::commands::types::{
    CatalogEntry, GadgetResponse, NativeOutcome,
};
use torchsnap_gadget_services::host_api::gadget_contract::{Gadget, GadgetShortcut, Search};
use torchsnap_gadget_services::host_api::search_order::SearchOrder;

use super::manifest::prefix_rules::{self, PrefixContext};
use torchsnap_base::console::{Level, Log, ThreadKey, ThreadKind};
use torchsnap_gadget_manifest::{Manifest, api};

use super::guest_lane::{
    GuestLane, GuestTarget, GuestUpdate, LaneLink, SlotLinks, SubscriptionSources, ViewTrees,
};
use super::judge::judge_settings_action;
use super::published_catalog::PublishedCatalog;
use super::start_probe::{StartProbe, Unobserved};
use crate::bindings::outcome_of;
use crate::runtime::clock::SystemClock;
use crate::runtime::instance::{GuestCallFailed, Traced, is_guest_call_failure};
use crate::runtime::lane::{Event, GadgetLane, LaneConfig, LaneError, LaneTarget, Queued};
use crate::runtime::requests::RequestTable;
use crate::runtime::{CachedComponent, SqlConfig, WasmGadgetInstance, WasmRuntime};
use torchsnap_gadget_services::gadget_source::source::GadgetSource;
use torchsnap_gadget_services::host_api::views::{EndReason, ViewSessions};

mod instance_slot;
mod migration_watch;
mod start;
mod teardown;

use instance_slot::InstanceSlot;
use migration_watch::{MigrationNotices, MigrationWatch, MigrationWatchEnd};
#[cfg(test)]
use start::check_described_prefixes;
use teardown::TeardownTimes;

// =========================================================
// WasmGadgetBridge
// =========================================================

/// Host-side representation of a WASM gadget. Owns the
/// manifest, a handle to the shared `WasmRuntime`, the
/// materialized `SqlConfig`, and the currently live
/// instance slot.
pub struct WasmGadgetBridge {
    manifest: Manifest,
    /// How the gadget's prefixes relate to the bundled gadgets'; without
    /// it only the shape rules apply to the prefixes it describes.
    prefix_context: Option<PrefixContext>,
    /// Materialized from the manifest's `[storage.sql]` section at
    /// construction, mirroring the `SqlStorageConfig` cap request built
    /// in `cap_requests_from_manifest`. Each instance opens its own
    /// connection from `caps.sql_storage` (`SqlStorageCap`); this field is
    /// exposed via `sql_config_for_tests()` so tests can assert on it
    /// without reaching into `caps`.
    #[allow(dead_code)]
    sql_config: SqlConfig,
    /// The live guest instance and what tears it down.
    slot: Arc<InstanceSlot>,
    /// How long a disable waits for a running call before it cuts it.
    teardown_times: TeardownTimes,
    /// How long a running lane call may last before the host stops
    /// waiting behind it.
    busy_times: BusyTimes,
    /// When the console hears of migrations that still run.
    migration_notices: MigrationNotices,
}

/// What a settings page shows for an action that failed without saying why.
const SETTINGS_ACTION_FAILED: &str = "The settings action failed";

/// How long a guest call has held the store when the host stops waiting
/// behind it.
#[derive(Clone, Copy)]
struct BusyTimes {
    /// A search is skipped. Every search that waits behind a call that does
    /// not end keeps a blocking-pool thread until the call's limit, so the
    /// searches typed in this time are all that wait; a shorter call is
    /// waited for, so the query typed last still gets its answer.
    skip_search: std::time::Duration,
    /// A disable or quit cuts the call at once instead of waiting for it.
    cut_at_once: std::time::Duration,
}

impl Default for BusyTimes {
    fn default() -> Self {
        Self {
            skip_search: std::time::Duration::from_millis(500),
            cut_at_once: std::time::Duration::from_secs(2),
        }
    }
}

impl WasmGadgetBridge {
    /// Build a `Vec<CapRequest>` from a parsed manifest and its
    /// gadget source. Reads migration SQL files from the source
    /// when `[storage.sql]` is declared.
    ///
    /// This is an inherent associated function (not on the
    /// `Gadget` trait) because WASM cap requests are
    /// instance-dependent (derived from the manifest), not
    /// statically known from the type.
    pub fn cap_requests_from_manifest(
        manifest: &Manifest,
        source: &dyn GadgetSource,
    ) -> anyhow::Result<Vec<torchsnap_gadget_services::caps::CapRequest>> {
        use anyhow::Context;
        use torchsnap_gadget_services::caps::CapRequest;

        let mut requests = Vec::new();

        if let Some(perms) = &manifest.permissions {
            // Parameterized caps — subsection presence = requested.
            if let Some(opener) = &perms.opener {
                requests.push(CapRequest::Opener {
                    permissions: opener.clone(),
                });
            }
            if let Some(http) = &perms.http {
                requests.push(CapRequest::Http {
                    permissions: http.clone(),
                });
            }
            if let Some(fs) = &perms.filesystem {
                requests.push(CapRequest::Filesystem {
                    permissions: fs.clone(),
                });
            }
            if !perms.command.is_empty() {
                requests.push(CapRequest::Command {
                    permissions: perms.command.clone(),
                });
            }

            if !perms.app_commands.is_empty() {
                requests.push(CapRequest::AppCommands {
                    permissions: perms.app_commands.clone(),
                });
            }

            if !perms.system_actions.is_empty() {
                requests.push(CapRequest::SystemActions {
                    permissions: perms.system_actions.clone(),
                });
            }

            // Boolean caps — explicitly opt-in.
            if perms.website_metadata {
                requests.push(CapRequest::WebsiteMetadata);
            }
            if perms.dark_mode {
                requests.push(CapRequest::DarkMode);
            }
            if !perms.launchables.is_empty() {
                requests.push(CapRequest::Launchables {
                    permissions: perms.launchables.clone(),
                });
            }
            if perms.clipboard {
                requests.push(CapRequest::Clipboard);
            }
            if perms.clipboard_watch {
                requests.push(CapRequest::ClipboardWatch);
            }
            if perms.app_icons {
                requests.push(CapRequest::IconCache);
            }
            if perms.path_resolver {
                requests.push(CapRequest::PathResolver);
            }
        }

        // A gadget reads its own settings and its own usage history
        // without asking: both are scoped to its id.
        requests.push(CapRequest::Settings);
        requests.push(CapRequest::Frecency);

        // SqlStorage: the `[storage.sql]` table is the grant. The
        // migration files come from the source.
        if let Some(sql_def) = manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
            let mut migration_contents = Vec::with_capacity(sql_def.migrations.len());
            for path in &sql_def.migrations {
                let bytes = source
                    .read_file(path)
                    .with_context(|| format!("read SQL migration file `{path}`"))?;
                let text = String::from_utf8(bytes)
                    .with_context(|| format!("SQL migration file `{path}` is not valid UTF-8"))?;
                migration_contents.push(text);
            }
            requests.push(CapRequest::SqlStorage {
                config: torchsnap_gadget_services::caps::SqlStorageConfig {
                    migrations: migration_contents,
                    max_bytes: sql_def.database_bytes(),
                },
            });
        }

        Ok(requests)
    }

    /// Replaces the waits of a disable that meets a running call.
    #[cfg(test)]
    fn with_teardown_times(
        mut self,
        idle_wait: std::time::Duration,
        abort_wait: std::time::Duration,
    ) -> Self {
        self.teardown_times = TeardownTimes {
            idle_wait,
            abort_wait,
        };
        self
    }

    /// Replaces the timers of the migration records, so a test fires them by
    /// hand.
    #[cfg(test)]
    fn with_migration_timers(mut self, timers: Arc<dyn crate::runtime::lane::Timers>) -> Self {
        self.migration_notices.timers = timers;
        self
    }

    /// Replaces the margin a lane caller waits past its answer wait, before
    /// the first enable.
    #[cfg(test)]
    fn with_lane_answer_margin(mut self, margin: std::time::Duration) -> Self {
        Arc::get_mut(&mut self.slot)
            .expect("no start has shared the slot yet")
            .lane_answer_margin = margin;
        self
    }

    /// Replaces both times a busy call is waited behind with `busy`.
    #[cfg(test)]
    fn with_busy_times(mut self, busy: std::time::Duration) -> Self {
        self.busy_times = BusyTimes {
            skip_search: busy,
            cut_at_once: busy,
        };
        self
    }

    /// Replaces the probe the start tells where it has got to, before the
    /// first start.
    #[cfg(test)]
    fn with_start_probe(mut self, probe: Arc<dyn StartProbe>) -> Self {
        Arc::get_mut(&mut self.slot)
            .expect("no start has shared the slot yet")
            .probe = probe;
        self
    }

    /// Say how this gadget's prefixes relate to the bundled gadgets', so
    /// `enable` can refuse one that sits under a bundled prefix.
    #[must_use]
    pub fn with_prefix_context(mut self, context: PrefixContext) -> Self {
        self.prefix_context = Some(context);
        self
    }

    /// Build a bridge from a parsed manifest, a handle to
    /// the shared runtime, and the gadget source.
    ///
    /// The bridge receives `Arc<ProvisionedCaps>` at construction
    /// — the host built them from the `cap_requests_from_manifest`
    /// output.
    ///
    /// Construction is cheap — no WASM compilation happens
    /// here. The `CachedComponent` compiles (or deserializes
    /// from the `compile_cache` directory) on first `acquire()`, which is
    /// triggered by `ensure_instance()` during `enable()`. The app passes
    /// the gadget's [`torchsnap_base::app_dirs::compile_cache_dir`].
    pub fn new(
        manifest: Manifest,
        runtime: Arc<WasmRuntime>,
        log: Log,
        source: Arc<dyn GadgetSource + Send + Sync>,
        app_data_dir: &std::path::Path,
        compile_cache: std::path::PathBuf,
        caps: Arc<torchsnap_gadget_services::caps::ProvisionedCaps>,
    ) -> anyhow::Result<Self> {
        let gadget_id = manifest.gadget.id.clone();
        let console = log.for_gadget(gadget_id.as_str());

        // SqlConfig tracks whether SQL storage was configured,
        // used by test helpers that verify SQL lifecycle.
        let sql_config = match manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
            None => SqlConfig::None,
            Some(_) => SqlConfig::Configured {
                db_path: torchsnap_base::app_dirs::gadget_database_path(app_data_dir, &gadget_id),
                migrations: Arc::new(vec![]),
            },
        };

        let cached = CachedComponent::new(runtime, log, Arc::clone(&source), compile_cache);

        let slot = Arc::new(InstanceSlot {
            gadget_id: gadget_id.clone(),
            session_ids: Arc::new(AtomicU64::new(0)),
            app_icons: caps.icon_cache.as_ref().map(|cache| {
                torchsnap_gadget_services::images::icons::AppIconResolver::new(Arc::clone(cache))
            }),
            launchables: caps.launchables.clone(),
            source,
            gadget_name: manifest.gadget.name.clone(),
            cached: Mutex::new(cached),
            instance: Mutex::new(None),
            caps: Arc::clone(&caps),
            console,
            crashed: AtomicBool::new(false),
            crash_hook: std::sync::OnceLock::new(),
            host_notes: std::sync::OnceLock::new(),
            effect_sink: std::sync::OnceLock::new(),
            request_ids: Arc::new(AtomicU64::new(0)),
            lane: Mutex::new(None),
            lane_answer_margin: LaneConfig::default().answer_margin,
            prefixes: std::sync::RwLock::new(Arc::from([])),
            views: std::sync::RwLock::new(Arc::from([])),
            published: std::sync::RwLock::new(None),
            starting: AtomicBool::new(false),
            abort_requested: Arc::new(AtomicBool::new(false)),
            search_owed: AtomicBool::new(false),
            start_failed: AtomicBool::new(false),
            probe: Arc::new(Unobserved),
        });

        Ok(Self {
            manifest,
            prefix_context: None,
            slot,
            sql_config,
            teardown_times: TeardownTimes::default(),
            busy_times: BusyTimes::default(),
            migration_notices: MigrationNotices::default(),
        })
    }

    /// Return a clone of the live instance, creating one
    /// via `runtime.instantiate` if the slot is empty.
    fn ensure_instance(&self) -> anyhow::Result<Arc<WasmGadgetInstance>> {
        self.slot.ensure_instance()
    }

    /// Take the instance out of the slot. The caller must
    /// drop every other `Arc` clone before the underlying `Store` can
    /// be freed.
    fn take_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.slot.take_instance()
    }
}

impl WasmGadgetBridge {
    /// Whether the manifest grants the `inline-view` permission. Without
    /// it, an inline view in the gadget's answer is dropped.
    fn inline_permitted(&self) -> bool {
        self.manifest
            .permissions
            .as_ref()
            .is_some_and(|permissions| permissions.inline_view)
    }

    /// The host's notes about this gadget, once the host handed them over.
    pub fn host_notes(
        &self,
    ) -> Option<&torchsnap_gadget_services::host_api::gadget_status::HostNotes> {
        self.slot.host_notes.get()
    }

    /// Write a record about this gadget for a bridge-level event
    /// that the instance's own call records do not cover.
    fn log(&self, level: Level, target: &'static str, message: String) {
        self.slot
            .console
            .write(level, target, message, Vec::new(), None);
    }

    /// Clone the live instance out of the slot for a guest call. `None`
    /// while the gadget is off, starts and has no instance yet, failed to
    /// start, or crashed.
    fn current_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.slot.current_instance()
    }

    /// Whether a call that finds no instance is a known gap between the
    /// host's gate and the slot: the gadget starts and has no instance yet,
    /// or its last start failed and the host has not turned it off yet.
    fn between_gate_and_instance(&self) -> bool {
        self.slot.starting.load(Ordering::SeqCst) || self.slot.start_failed.load(Ordering::SeqCst)
    }

    /// Log a call that found no instance. Three empty slots are expected,
    /// the calls that passed the host's gate before the gadget's state
    /// changed: the tail of a crash, a start that opens the database and
    /// runs the migrations before it builds the instance, and a failed
    /// start, until the next start, since the host turns the gadget off
    /// only once `enable()` returned. Any other empty slot is a host bug.
    fn log_dispatched_while_disabled(&self, method: &str) {
        let expected = if self.slot.crashed.load(Ordering::Relaxed) {
            Some("on a crashed gadget")
        } else if self.slot.starting.load(Ordering::SeqCst) {
            Some("while the gadget starts")
        } else if self.slot.start_failed.load(Ordering::SeqCst) {
            Some("after the gadget failed to start")
        } else {
            None
        };
        match expected {
            Some(when) => self.log(
                Level::Debug,
                "gadget.bridge",
                format!("{method} dispatched {when}"),
            ),
            None => self.log(
                Level::Error,
                "gadget.bridge",
                format!("bug: {method} dispatched on disabled gadget"),
            ),
        }
    }

    /// Runs `event` alone in a `gadget-events` call on the gadget's lane and
    /// waits for its answer. `call` names the entry point in the errors.
    ///
    /// The lane answers a failed call with its text only. A call that
    /// crashed the instance has set `crashed` by then, and its text is the
    /// one line the footer shows. Anything else is the gadget's own error.
    fn run_alone(
        &self,
        call: &str,
        event: Event,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<GuestUpdate> {
        let (Some(instance), Some(lane)) = (self.current_instance(), self.slot.lane()) else {
            self.log_dispatched_while_disabled(&format!("{call}()"));
            anyhow::bail!("{call}() called on disabled gadget");
        };
        let queued = Queued { event, stamp };
        lane.run_awaited(queued, instance.answer_wait())
            .map_err(|error| self.lane_failure(call, error))
    }

    /// What the caller of a lane job reads when the job failed.
    fn lane_failure(&self, call: &str, error: LaneError) -> anyhow::Error {
        match error {
            LaneError::Failed(message) if self.slot.crashed.load(Ordering::Relaxed) => {
                anyhow::anyhow!(message)
            }
            LaneError::Failed(message) => {
                anyhow::anyhow!("gadget {call}() returned error: {message}")
            }
            LaneError::Closed if self.slot.crashed.load(Ordering::Relaxed) => {
                anyhow::anyhow!("the gadget stopped")
            }
            LaneError::Closed => anyhow::anyhow!("the gadget was turned off"),
            LaneError::NotStarted => anyhow::anyhow!("the gadget did not answer in time"),
            // The call goes on, and its answer still reaches the launcher as
            // a background call's would.
            LaneError::NoAnswer => anyhow::anyhow!("the gadget is still working on it"),
            LaneError::Panicked => anyhow::anyhow!("the gadget's call failed in the host"),
        }
    }

    /// Tear the gadget down when `result` is the failure of a guest call.
    /// Wasmtime poisons the store on such a failure, so the instance
    /// could not be entered again. `InstanceSlot::quarantine` tears down
    /// only the instance the slot still holds, so a stale call does not
    /// touch a newer instance.
    fn guest_result<T>(
        &self,
        instance: &Arc<WasmGadgetInstance>,
        result: anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        if let Err(error) = &result
            && is_guest_call_failure(error)
        {
            self.slot.quarantine(instance, error);
        }
        result
    }
}

impl Gadget for WasmGadgetBridge {
    fn id(&self) -> &GadgetId {
        &self.slot.gadget_id
    }

    fn settings_page(&self) -> Option<torchsnap_base::settings::page::SettingsPage> {
        self.manifest.settings_page.clone()
    }

    fn initialize_settings(&self, mut settings: SettingsInit) -> SettingsInit {
        for (key, toml_value) in &self.manifest.settings {
            if let Ok(json_value) = serde_json::to_value(toml_value) {
                settings = settings.ensure(key, json_value);
            }
        }
        for shortcut in self.shortcuts() {
            settings = settings.ensure(&shortcut.settings_key, shortcut.default_shortcut);
        }
        settings
    }

    /// The manifest's `[shortcuts]`. The combo is stored under
    /// `shortcut.<id>`, the key a settings page's shortcut item names.
    fn shortcuts(&self) -> Vec<GadgetShortcut> {
        self.manifest
            .shortcuts
            .iter()
            .map(|(id, def)| GadgetShortcut {
                id: id.clone(),
                label: def.label.clone(),
                default_shortcut: def.default.clone(),
                settings_key: format!("{SHORTCUT_KEY_PREFIX}{id}"),
            })
            .collect()
    }

    fn enable(&self) -> anyhow::Result<()> {
        self.start()
    }

    fn abort_start(&self) {
        // The flag first: a start that has not put its instance into the
        // slot yet finds it there, and one that has is cut below. It is set
        // even when no start runs, since `enable()` resets it before it
        // marks the start as running and a cut in between would be lost;
        // the next `enable()` resets it again.
        //
        // A cut that lands after the drain took the start and before
        // `enable()` resets the flag is lost: the start runs to its end, and
        // the off queued behind it turns the gadget off then. The reset at
        // the start is what lets an off for a gadget that does not run, and
        // an off followed by an on that coalesced over it, leave the next
        // start alone, so the window stays.
        self.slot.abort_requested.store(true, Ordering::SeqCst);
        if !self.slot.starting.load(Ordering::SeqCst) {
            return;
        }
        if let Some(instance) = self.current_instance() {
            instance.abort();
        }
    }

    fn abort_calls(&self) {
        // An abort flag on an idle instance would also cut the guest's
        // `disable()` that `disable_by` calls after the wait.
        if let Some(instance) = self.current_instance()
            && instance.has_running_calls()
        {
            instance.abort();
        }
    }

    fn begin_shutdown(&self) {
        // A start that still runs would hold the lifecycle lock that the
        // disable waits for until its time limit.
        self.abort_start();
        if let Some(lane) = self.slot.lane() {
            lane.close_with(EndReason::Disabled);
        }
    }

    fn disable(&self) {
        self.disable_by(std::time::Instant::now() + self.teardown_times.idle_wait);
    }

    fn disable_by(&self, deadline: std::time::Instant) {
        self.tear_down_by(deadline);
    }

    /// The stats tree as the gadget wrote it; the gadget host checks it, as
    /// it checks a native gadget's.
    fn stats(&self, item: &str) -> anyhow::Result<torchsnap_gadget_ui::wire::TreeJson> {
        let (Some(instance), Some(lane)) = (self.current_instance(), self.slot.lane()) else {
            self.log_dispatched_while_disabled("stats()");
            anyhow::bail!("stats() called on disabled gadget");
        };
        let tree = lane
            .run_stats(item, instance.answer_wait())
            .map_err(|error| self.lane_failure("stats", error))?;
        Ok(torchsnap_gadget_ui::wire::TreeJson::from_json(tree))
    }

    /// The text of the first `show-message` is the failure the action
    /// reports. A problem report and a request to search again need no user
    /// stamp and go to the host without one. The other effects have no
    /// place on a settings page.
    fn settings_action(
        &self,
        item: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply>
    {
        let update = self.run_alone(
            "settings_action",
            Event::SettingsAction(item.to_owned()),
            stamp,
        )?;
        let outcome = outcome_of(update.update.effects, &self.slot.console, update.op);
        let judged = judge_settings_action(outcome.effects);
        for (name, count) in &judged.dropped {
            torchsnap_base::record!(
                self.slot.console.with_op(update.op),
                Warn,
                "gadget.effect",
                effect = *name,
                count = *count as u64;
                "Dropped {count} {name} effect(s) of a settings action: they have no meaning there"
            );
        }
        if !judged.honoured.is_empty() {
            self.slot.honour(None, update.op, judged.honoured);
        }
        // A blank text would read as success on the page, which shows the
        // message as the item's error only when there is one.
        let message = judged.message.map(|text| {
            if text.trim().is_empty() {
                SETTINGS_ACTION_FAILED.to_owned()
            } else {
                text
            }
        });
        Ok(torchsnap_gadget_services::host_api::gadget_contract::SettingsActionReply { message })
    }

    fn set_crash_hook(
        &self,
        hook: torchsnap_gadget_services::host_api::gadget_contract::CrashHook,
    ) {
        torchsnap_base::best_effort::discard(
            self.slot.crash_hook.set(hook),
            "the host installs one hook per gadget; a second install is ignored",
        );
    }

    /// Keeps the handle for the bridge's own host code and hands it to
    /// the gadget's SQL storage, which notes a worker that outlives a call.
    fn set_host_notes(&self, notes: torchsnap_gadget_services::host_api::gadget_status::HostNotes) {
        if let Some(storage) = &self.slot.caps.sql_storage {
            storage.set_host_notes(notes.clone());
        }
        // The slot first: an instance built from now on takes the handle
        // from there, and one built before is handed it below, so none is
        // missed in between.
        torchsnap_base::best_effort::discard(
            self.slot.host_notes.set(notes),
            "the host hands one handle per gadget; a second one is ignored",
        );
        if let Some(instance) = self.current_instance()
            && let Some(notes) = self.slot.host_notes.get()
        {
            instance.set_host_notes(notes.clone());
        }
    }

    fn set_effect_sink(
        &self,
        sink: Arc<dyn torchsnap_gadget_services::host_api::gadget_contract::GadgetEffectSink>,
    ) {
        torchsnap_base::best_effort::discard(
            self.slot.effect_sink.set(sink),
            "the host installs one sink per gadget; a second install is ignored",
        );
    }

    fn setting_changed(&self, key: &str, value: serde_json::Value) {
        // The host's CoalescingDispatcher (ADR 0013) has
        // already deduplicated rapid same-key writes by the
        // time we get here. Re-encode the JSON value as a
        // string for the WIT crossing — same encoding as
        // `settings::get`.
        let json = match serde_json::to_string(&value) {
            Ok(s) => s,
            Err(e) => {
                self.log(
                    Level::Error,
                    "gadget.setting",
                    format!("serialize setting value for `{key}`: {e}"),
                );
                return;
            }
        };
        let Some(lane) = self.slot.lane() else {
            self.log_dispatched_while_disabled(&format!("setting_changed({key})"));
            return;
        };
        lane.enqueue(Queued {
            event: Event::Setting {
                key: key.to_owned(),
                value: json,
            },
            stamp: None,
        });
    }

    /// Sends the press to the guest's `gadget-events.update` (ADR 15) and
    /// returns the effects it answers with.
    fn handle_shortcut(
        &self,
        shortcut_id: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let update = self.run_alone(
            "handle_shortcut",
            Event::Shortcut(shortcut_id.to_owned()),
            stamp,
        )?;
        Ok(outcome_of(
            update.update.effects,
            &self.slot.console,
            update.op,
        ))
    }

    fn search_prefixes(&self) -> Arc<[String]> {
        Arc::clone(&self.slot.prefixes.read().expect("prefixes not poisoned"))
    }

    fn views(&self) -> Arc<[ViewInfo]> {
        Arc::clone(&self.slot.views.read().expect("views not poisoned"))
    }

    fn may_offer_inline(&self) -> bool {
        self.inline_permitted()
    }

    fn answers_root_query(&self) -> bool {
        self.manifest.query.root
    }

    fn view_sessions(&self) -> Option<Arc<dyn ViewSessions>> {
        self.slot.lane().map(|lane| lane as Arc<dyn ViewSessions>)
    }
}

/// The component's command strings pass through unchanged: the
/// component encoded them in `search()` and decodes them itself when
/// `gadget-events.update` hands one back as an `action` event.
impl Search for WasmGadgetBridge {
    /// The list the running instance published, read without a guest
    /// call, the instance lock or the store lock, so it answers at once
    /// while a lane call runs or a start builds its instance. A gadget that
    /// is not running has no list.
    fn entries(&self) -> Arc<[CatalogEntry]> {
        let Some(catalog) = self
            .slot
            .published
            .read()
            .expect("catalog slot not poisoned")
            .clone()
        else {
            return Arc::from([]);
        };
        catalog.snapshot(|entries| {
            crate::bindings::accept_catalog_icons(entries, &self.slot.icon_grants())
        })
    }

    fn execute(
        &self,
        command: &str,
        stamp: Option<torchsnap_gadget_services::host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let update = self.run_alone("execute", Event::Action(command.to_owned()), stamp)?;
        Ok(outcome_of(
            update.update.effects,
            &self.slot.console,
            update.op,
        ))
    }

    fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
        order: SearchOrder,
    ) -> Option<GadgetResponse> {
        // A start holds the instance slot while it compiles and
        // instantiates, which runs guest code under the long call limit, and
        // the gadget has nothing to answer before its start ends.
        if self.slot.starting.load(Ordering::SeqCst) {
            self.slot
                .owe_search(|| self.slot.starting.load(Ordering::SeqCst));
            return None;
        }
        let Some(instance) = self.current_instance() else {
            // A search runs per keystroke, so the expected gaps would write
            // a record per key.
            if !self.between_gate_and_instance() {
                self.log_dispatched_while_disabled("search()");
            }
            return None;
        };
        // Every keystroke would park another thread on the store behind a
        // call that has run too long, a lane call or a direct one. No
        // record: it would be one per key.
        if instance
            .running_for()
            .is_some_and(|spent| spent > self.busy_times.skip_search)
        {
            self.slot.owe_search(|| instance.running_for().is_some());
            return None;
        }
        match self.guest_result(&instance, instance.search(query, matched_prefix, order)) {
            // `None` is "gadget not participating": disabled, errored, or
            // an answer without rows or an inline view. An empty rows tree
            // passes through, so the host can forward it and evict the
            // gadget's stale rows in the launcher.
            Ok(Some((answer, wake))) => {
                if wake && let Some(lane) = self.slot.lane() {
                    lane.request_wake();
                }
                let mut converted = crate::ui_tree::convert_answer(
                    answer,
                    &self.slot.icon_grants(),
                    self.inline_permitted(),
                );
                // The package files of an inline view come through the
                // intake of the instance's views, so a search and a view
                // share its cache and the files it could not read.
                let lane = self.slot.lane();
                crate::ui_tree::complete_inline(
                    &mut converted.response,
                    lane.as_ref().map(|lane| &lane.target().views().images),
                    &mut converted.warnings,
                );
                for warning in converted.warnings {
                    self.log(Level::Warn, "gadget.search", warning);
                }
                for record in converted.ui_records {
                    self.log(Level::Warn, "gadget.ui", record);
                }
                converted.response
            }
            // A newer search overtook this one: the gadget was not asked,
            // so nothing it sent before is evicted or taken back.
            Ok(None) => None,
            // The instance wrote the Error.
            Err(_) => None,
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
impl WasmGadgetBridge {
    /// The lane of the live instance.
    fn lane(&self) -> Option<Arc<GuestLane>> {
        self.slot
            .lane
            .lock()
            .expect("lane slot not poisoned")
            .clone()
    }

    /// Whether the instance slot is currently populated.
    /// Tests use this to observe lifecycle transitions
    /// without unlocking the slot manually.
    pub(crate) fn instance_is_some(&self) -> bool {
        self.slot.current_instance().is_some()
    }

    /// Weak clone of the current instance for drop
    /// verification: tests hold the returned `Weak`, run
    /// the tear-down path, and assert that `upgrade()`
    /// returns `None`.
    pub(crate) fn instance_weak(&self) -> Option<std::sync::Weak<WasmGadgetInstance>> {
        self.slot.current_instance().as_ref().map(Arc::downgrade)
    }

    /// Expose the cached `SqlConfig` for test assertions.
    pub(crate) fn sql_config_for_tests(&self) -> &SqlConfig {
        &self.sql_config
    }

    /// Whether the constructor built an `AppIconResolver` — present
    /// iff the `icon_cache` capability was provisioned.
    pub(crate) fn has_app_icon_resolver(&self) -> bool {
        self.slot.app_icons.is_some()
    }
}

#[cfg(test)]
#[path = "../hostile_tests.rs"]
mod hostile_tests;

#[cfg(test)]
#[path = "../bridge_tests/mod.rs"]
mod tests;
