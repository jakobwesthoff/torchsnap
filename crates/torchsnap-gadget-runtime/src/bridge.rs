// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget Bridge
//
// Host-side representation of a WASM gadget. Owns the
// gadget's full lifecycle: compiles the component at
// construction, lazily instantiates a `WasmGadgetInstance`
// on enable, and drops it on disable so the wasmtime
// `Store` and all guest-side linear memory are reclaimed.
// Implements the native `Gadget` trait so WASM gadgets
// participate in the existing `GadgetHost` dispatch
// pipeline alongside native gadgets.
// =========================================================

use std::ops::ControlFlow;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Context;
use chrono::Utc;
use cron::Schedule;
use tokio::task::JoinHandle;
use torchsnap_gadget_ui::ViewInfo;

use torchsnap_host_api::commands::types::{CatalogEntry, GadgetResponse, NativeOutcome};
use torchsnap_host_api::entry_store::SearchOrder;
use torchsnap_host_api::gadget_contract::{ErasedSearch, Gadget, GadgetShortcut};
use torchsnap_settings::SettingsInit;
use torchsnap_settings::page::SHORTCUT_KEY_PREFIX;

use super::manifest::prefix_rules::{self, PrefixContext};
use super::manifest::{Manifest, api};
use torchsnap_console::{Level, Log};

use super::bindings::exports::torchsnap::gadget::gadget_events::GadgetUpdate;
use super::bindings::outcome_of;
use super::guest_lane::{GuestLane, GuestTarget, LaneLink, RuntimeTimers, SlotLinks, ViewTrees};
use super::judge::judge_settings_action;
use super::published_catalog::PublishedCatalog;
use super::runtime::clock::SystemClock;
use super::runtime::instance::{GuestCallFailed, is_guest_call_failure};
use super::runtime::lane::{Event, GadgetLane, LaneConfig, LaneError, LaneTarget, Queued};
use super::runtime::requests::RequestTable;
use super::runtime::{CachedComponent, SqlConfig, WasmGadgetInstance, WasmRuntime};
use torchsnap_gadget_source::source::GadgetSource;
use torchsnap_host_api::views::{EndReason, ViewSessions};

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
    gadget_id: String,
    /// Materialized from the manifest's `[storage.sql]` section at
    /// construction, mirroring the `SqlStorageConfig` cap request built
    /// in `cap_requests_from_manifest`. Each instance opens its own
    /// connection from `caps.sql_storage` (`SqlStorageCap`); this field is
    /// exposed via `sql_config_for_tests()` so tests can assert on it
    /// without reaching into `caps`.
    #[allow(dead_code)]
    sql_config: SqlConfig,
    /// Retained so `enable()` can stash it on `GadgetState`
    /// for the `assets::read` / `assets::exists` host
    /// imports, which call into the source at runtime
    /// (during guest `enable`, search, messaging) long after
    /// bridge construction.
    ///
    /// Stored as `Arc<_>` because the same underlying source
    /// is simultaneously retained by the `GadgetSourceRegistry`,
    /// from which `torchsnap-app` reads gadget icon files.
    /// Two independent owners of the same source — shared
    /// ownership = `Arc`. `Box` would force a double-open
    /// (re-mmap'ing the zip for `ArchiveSource`) or break
    /// the registry side of the contract.
    ///
    /// The `+ Send + Sync` bound is required by the dyn
    /// type signature because the bridge crosses threads
    /// via the scheduler tokio tasks. The `GadgetSource`
    /// trait itself is already declared
    /// `pub trait GadgetSource: Send + Sync`, so every impl
    /// already qualifies — the bound here is purely a
    /// compile-time assertion.
    gadget_source: Arc<dyn GadgetSource + Send + Sync>,
    /// Resolves WIT `app-icon` entry icons to cached icon paths.
    /// Present iff the gadget holds the `icon-cache` capability;
    /// `None` otherwise, in which case `AppIcon` entries are
    /// dropped with a warning when the catalog is read and when a
    /// search answer is converted.
    app_icon_resolver: Option<torchsnap_images::icons::AppIconResolver>,
    /// Keeps the repair records of a gadget's search answers to one per
    /// window.
    /// One limit on repair records for the gadget's searches and views.
    ui_repairs: Arc<Mutex<super::ui_tree::UiRecordLimiter>>,
    /// The live guest instance and what tears it down. Shared with the
    /// scheduler task, which must be able to report a crash.
    slot: Arc<InstanceSlot>,
    /// Console handle whose records are about this gadget.
    console: Log,
    /// Pre-parsed `[schedules.<id>]` entries from the manifest. The
    /// raw schedule strings are validated at manifest load
    /// time; this list holds the parsed `cron::Schedule`s
    /// alongside their ids ready to be consumed by the
    /// scheduler loop in `enable()`.
    parsed_tasks: Vec<ParsedTask>,
    /// How long a disable waits for a running call before it cuts it.
    teardown_times: TeardownTimes,
    /// How long a running lane call may last before the host stops
    /// waiting behind it.
    busy_times: BusyTimes,
    /// When the console hears of migrations that still run.
    migration_notices: MigrationNotices,
    /// Runs in `enable()` before the instance exists, so a test can make
    /// something happen in the window a cold compile opens.
    #[cfg(test)]
    before_instance: Mutex<Option<BeforeInstance>>,
    /// Runs at the end of a start that succeeded, after the start's last
    /// guest call, so a test can cut the start there.
    #[cfg(test)]
    after_start: Mutex<Option<BeforeInstance>>,
    /// Runs right after the guest's `start` returned, so a test can cut the
    /// start there.
    #[cfg(test)]
    after_guest_start: Mutex<Option<BeforeInstance>>,
}

/// What a test runs in `enable()` before the instance exists.
#[cfg(test)]
type BeforeInstance = Box<dyn Fn(&WasmGadgetBridge) + Send + Sync>;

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

/// What the record says when the instance leaves its slot (a turn-off, a
/// failed start) and takes the note of a slow call that still runs.
const TURNED_OFF_RESOLVED: &str = "The gadget stopped running while a call of it ran long.";

/// What the record says when a crash takes the note of a slow call; the
/// crash has a note of its own.
const CRASHED_RESOLVED: &str = "The gadget crashed while a call of it ran long.";

/// When the console hears that a gadget's database is still opening, which
/// is its migrations running.
#[derive(Clone)]
struct MigrationNotices {
    /// The first record.
    first: std::time::Duration,
    /// Every record after it.
    every: std::time::Duration,
    timers: Arc<dyn super::runtime::lane::Timers>,
}

impl Default for MigrationNotices {
    fn default() -> Self {
        Self {
            first: std::time::Duration::from_secs(2),
            every: std::time::Duration::from_secs(30),
            timers: Arc::new(RuntimeTimers),
        }
    }
}

/// The records of one open of a gadget's database. The timer jobs and the
/// start thread take turns under `state`: a job that fires after the open
/// ended finds `done` and writes nothing, so no "still running" record can
/// follow the closing one, and a job that is writing holds the closing
/// record back until it is written.
struct MigrationWatch {
    started: std::time::Instant,
    every: std::time::Duration,
    timers: Arc<dyn super::runtime::lane::Timers>,
    console: Log,
    gadget_name: String,
    state: Mutex<MigrationNoticeState>,
}

#[derive(Default)]
struct MigrationNoticeState {
    done: bool,
    /// Ends the armed timer early, so its task does not sleep out the rest.
    armed: Option<super::runtime::lane::TimerCancel>,
    written: bool,
}

/// Ends a [`MigrationWatch`] when it drops: no more records, and the armed
/// timer is cancelled.
struct MigrationWatchEnd(Arc<MigrationWatch>);

impl Drop for MigrationWatchEnd {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.done = true;
        if let Some(armed) = state.armed.take() {
            armed.cancel();
        }
    }
}

impl MigrationWatch {
    fn lock(&self) -> std::sync::MutexGuard<'_, MigrationNoticeState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Arms the first record `delay` from now.
    fn arm(self: &Arc<Self>, delay: std::time::Duration) {
        let mut state = self.lock();
        self.arm_locked(&mut state, delay);
    }

    /// Arms the next record. Called with the state held, so the end of the
    /// open either sees this timer and cancels it, or this job sees `done`.
    fn arm_locked(self: &Arc<Self>, state: &mut MigrationNoticeState, delay: std::time::Duration) {
        let watch = Arc::clone(self);
        state.armed = Some(
            self.timers
                .after(delay, Box::new(move || watch.still_running())),
        );
    }

    fn still_running(self: &Arc<Self>) {
        let mut state = self.lock();
        if state.done {
            return;
        }
        state.written = true;
        torchsnap_console::record!(
            self.console,
            Info,
            "gadget.cap.sql";
            "Opening the database of {}: its migrations have run for {} s",
            self.gadget_name,
            self.started.elapsed().as_secs()
        );
        self.arm_locked(&mut state, self.every);
    }

    /// The open returned `opened`; `cut` says the start was cut meanwhile.
    fn finish(&self, opened: &anyhow::Result<torchsnap_storage::GuestDatabase>, cut: bool) {
        let mut state = self.lock();
        state.done = true;
        if let Some(armed) = state.armed.take() {
            armed.cancel();
        }
        if !state.written {
            return;
        }
        let took = self.started.elapsed().as_secs_f64();
        let name = &self.gadget_name;
        match opened {
            Ok(_) => torchsnap_console::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "The database of {name} opened after {took:.1} s"
            ),
            Err(_) if cut => torchsnap_console::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "Stopped the migrations of {name} after {took:.1} s: the gadget was turned off"
            ),
            Err(error) => torchsnap_console::record!(
                self.console,
                Warn,
                "gadget.cap.sql";
                "Opening the database of {name} failed after {took:.1} s: {error:#}"
            ),
        }
    }
}

/// What a start answers when the switch went off or the app quit while it
/// ran.
const TURNED_OFF_WHILE_STARTING: &str = "the gadget was turned off while it started";

/// The waits of a disable that meets a running call.
#[derive(Clone, Copy)]
struct TeardownTimes {
    /// For the running call to finish by itself.
    idle_wait: std::time::Duration,
    /// For it to stop after it was cut.
    abort_wait: std::time::Duration,
}

impl Default for TeardownTimes {
    fn default() -> Self {
        Self {
            idle_wait: std::time::Duration::from_secs(3),
            abort_wait: std::time::Duration::from_secs(1),
        }
    }
}

// =========================================================
// InstanceSlot
// =========================================================

/// The live guest instance of a bridge and what it takes to tear it down.
/// The scheduler task holds a clone, so a crash it sees ends in the same
/// teardown as one a search sees.
struct InstanceSlot {
    gadget_id: String,
    /// Mints the ids of the gadget's view sessions across its instances.
    session_ids: Arc<AtomicU64>,
    /// Resolves the app icons of the gadget's views.
    view_icons: Option<torchsnap_images::icons::AppIconResolver>,
    /// The bridge's limit on repair records, shared with the views.
    ui_repairs: Arc<Mutex<super::ui_tree::UiRecordLimiter>>,
    /// The gadget's package, which the views' trees name image files of.
    view_files: Arc<dyn GadgetSource + Send + Sync>,
    gadget_name: String,
    /// Disk-cached compiled component with lazy acquire/release.
    /// Owns the `Arc<WasmRuntime>` reference internally.
    cached: Mutex<CachedComponent>,
    /// Live guest instance, or `None` while disabled or crashed.
    ///
    /// **Lock discipline**: never call into the guest while
    /// holding this lock. Every access is
    /// `lock → Arc::clone → drop lock → call`, so the lock
    /// only covers slot creation / teardown. The
    /// `WasmGadgetInstance`'s inner store mutex is what
    /// serializes guest calls.
    instance: Mutex<Option<Arc<WasmGadgetInstance>>>,
    caps: Arc<torchsnap_caps::ProvisionedCaps>,
    /// Console handle whose records are about this gadget.
    console: Log,
    /// Set when a crash took the instance, cleared when the next one is
    /// built. Calls that find the slot empty while it is set are the
    /// expected tail of the crash.
    crashed: AtomicBool,
    /// Tokio handle for the running scheduler loop. `None`
    /// while the gadget is disabled or when the gadget has
    /// no `[schedules]` declared. The `Mutex` covers the
    /// `enable()` / `disable()` swap, not the loop itself.
    scheduler_handle: Mutex<Option<JoinHandle<()>>>,
    /// Co-operative shutdown flag the scheduler loop
    /// checks before each due task it queues.
    /// `tokio::JoinHandle::abort()` only takes effect at
    /// the next `await` point, for the scheduler the next
    /// `tokio::time::sleep`. Without this flag, a due task
    /// would still be queued
    /// against a half-disabled gadget between
    /// `stop_scheduler()` and the actual abort. Setting
    /// the flag in `stop_scheduler` and checking it both
    /// before and after every guest call closes the
    /// window.
    scheduler_shutdown: Arc<AtomicBool>,
    /// Where the host wants to hear about a crash.
    crash_hook: std::sync::OnceLock<torchsnap_host_api::gadget_contract::CrashHook>,
    /// The host's notes about the gadget, for host code of its runtime.
    host_notes: std::sync::OnceLock<torchsnap_host_api::gadget_status::HostNotes>,
    /// Where the effects of the gadget's background calls go.
    effect_sink:
        std::sync::OnceLock<Arc<dyn torchsnap_host_api::gadget_contract::GadgetEffectSink>>,
    /// Numbers the requests of every instance this slot builds, so a request
    /// id never repeats and an old instance cannot reach a newer table.
    request_ids: Arc<AtomicU64>,
    /// The lane of the live instance. Built and dropped with it.
    lane: Mutex<Option<Arc<GuestLane>>>,
    /// The prefixes the running gadget described. Empty while it does not
    /// run, so the host routes nothing to it.
    prefixes: std::sync::RwLock<Arc<[String]>>,
    /// The views the running gadget described, kept and cleared with its
    /// prefixes.
    views: std::sync::RwLock<Arc<[ViewInfo]>>,
    /// The catalog of the instance in the slot, set and cleared with it.
    /// The catalog search reads it here and not through `instance`, whose
    /// lock a start holds while it compiles and instantiates the component.
    published: std::sync::RwLock<Option<Arc<PublishedCatalog>>>,
    /// Set while `enable()` runs, so a switch that goes off meanwhile can
    /// cut the start.
    starting: AtomicBool,
    /// Set by a cut of the running start. The start may be opening its
    /// database or building its instance, which no cut of an instance can
    /// reach yet: the migrations read it while they run, and the start
    /// looks here before it opens the database and once the instance is in
    /// the slot.
    abort_requested: Arc<AtomicBool>,
    /// A search of the gadget was skipped because a call of it ran long or
    /// it was starting. When that call or the start ends, the host is asked
    /// to search the gadget again for the query on screen.
    search_owed: AtomicBool,
    /// Set when the last `enable()` failed, until the next one begins. The
    /// host turns the gadget off only once `enable()` returned, so calls
    /// that passed its gate before find the slot empty.
    start_failed: AtomicBool,
    /// The request table of every instance this slot built, kept so a test
    /// can look into one after its start failed and the lane is gone.
    #[cfg(test)]
    built_tables: Mutex<Vec<Arc<RequestTable>>>,
    /// Runs while `ensure_instance` holds the instance lock, before the
    /// component is instantiated, so a test can hold a start inside the
    /// window a cold compile opens.
    #[cfg(test)]
    instantiating: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl InstanceSlot {
    /// Return a clone of the live instance, creating one
    /// via `runtime.instantiate` if the slot is empty.
    fn ensure_instance(self: &Arc<Self>) -> anyhow::Result<Arc<WasmGadgetInstance>> {
        let mut slot = self.instance.lock().expect("instance slot not poisoned");
        if let Some(existing) = slot.as_ref() {
            return Ok(Arc::clone(existing));
        }

        #[cfg(test)]
        if let Some(hook) = &*self.instantiating.lock().expect("not poisoned") {
            hook();
        }

        let instance = self
            .cached
            .lock()
            .expect("cached component not poisoned")
            .instantiate(Arc::clone(&self.caps))
            .with_context(|| format!("instantiate WASM gadget `{}`", self.gadget_id))?;

        // The table needs the lane to report a finished request and the
        // lane needs the instance, so the lane is bound to the table's link
        // last.
        let link = Arc::new(LaneLink::default());
        let clock: Arc<dyn super::runtime::clock::Clock> = Arc::new(SystemClock);
        let table = Arc::new(RequestTable::new(
            Arc::clone(&self.request_ids),
            Arc::clone(&clock),
            {
                let link = Arc::clone(&link);
                move |completion| link.completed(completion)
            },
        ));
        instance.set_requests(Arc::clone(&table));
        if let Some(notes) = self.host_notes.get() {
            instance.set_host_notes(notes.clone());
        }
        // A search skipped behind a long call is owed until the last call of
        // the instance ends.
        instance.set_on_idle({
            let slot = Arc::downgrade(self);
            move || {
                if let Some(slot) = slot.upgrade() {
                    slot.pay_owed_search();
                }
            }
        });
        #[cfg(test)]
        self.built_tables
            .lock()
            .expect("not poisoned")
            .push(Arc::clone(&table));
        let arc = Arc::new(instance);
        let links: Arc<dyn SlotLinks> = Arc::clone(self) as Arc<dyn SlotLinks>;
        // Held until the gadget has started and answered its first update,
        // so nothing reaches it half-started.
        let target = GuestTarget::new(
            Arc::clone(&arc),
            table,
            Arc::downgrade(&links),
            Arc::clone(&clock),
            self.console.clone(),
            Arc::new(RuntimeTimers),
            Arc::clone(&link),
        )
        .with_views(ViewTrees {
            gadget_id: self.gadget_id.clone(),
            app_icons: self.view_icons.clone(),
            repairs: Arc::clone(&self.ui_repairs),
            // A new instance brings a new intake, so a reload or an update
            // reads the package's files afresh.
            images: super::view_images::ImageIntake::new(Some({
                let source = Arc::clone(&self.view_files);
                Arc::new(move |path: &str, cap: u64| source.read_file_capped(path, cap))
            })),
            markdown: super::view_markdown::MarkdownIntake::default(),
            opener: self.caps.opener.clone(),
        });
        let lane = Arc::new(GadgetLane::new_held(
            Arc::new(target),
            clock,
            Arc::new(RuntimeTimers),
            LaneConfig::default(),
            Arc::clone(&self.session_ids),
        ));
        link.bind(&lane);
        arc.set_notify({
            let link = Arc::clone(&link);
            Arc::new(move |session, message| link.notify(session, message))
        });
        *self.lane.lock().expect("lane slot not poisoned") = Some(lane);

        *self.published.write().expect("catalog slot not poisoned") =
            Some(Arc::clone(arc.published()));
        *slot = Some(Arc::clone(&arc));
        self.crashed.store(false, Ordering::Relaxed);
        Ok(arc)
    }

    fn take_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.drop_lane(EndReason::Disabled);
        let taken = self
            .instance
            .lock()
            .expect("instance slot not poisoned")
            .take();
        if let Some(instance) = &taken {
            instance.retire_slow_report(TURNED_OFF_RESOLVED);
        }
        taken
    }

    /// Ends everything that belongs to the instance that leaves: queued
    /// jobs are dropped and nothing new is accepted, the timers stop, the
    /// requests the gadget started are cancelled and its prefixes no longer
    /// route. The open views hear `Ended` for `reason`. A call that runs
    /// finishes. Returns the lane it took, which a disable waits for.
    fn drop_lane(&self, reason: EndReason) -> Option<Arc<GuestLane>> {
        let lane = self.lane.lock().expect("lane slot not poisoned").take();
        if let Some(lane) = &lane {
            lane.close_with(reason);
            lane.target().shutdown();
        }
        *self.prefixes.write().expect("prefixes not poisoned") = Arc::from([]);
        *self.views.write().expect("views not poisoned") = Arc::from([]);
        *self.published.write().expect("catalog slot not poisoned") = None;
        lane
    }

    /// Tears down an instance whose start failed after the slot built it.
    /// The guest's `disable` runs only when the store is healthy and the
    /// guest had started, so a gadget that already spawned tasks gets to
    /// stop them.
    fn fail_start(&self, instance: Arc<WasmGadgetInstance>, guest_started: bool) {
        self.stop_scheduler();
        let _ = self.take_instance();
        if guest_started {
            torchsnap_base::best_effort::discard(
                instance.disable(),
                "the instance records its own failures in the console",
            );
        }
        instance.clear_caps();
    }

    fn current_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.instance
            .lock()
            .expect("instance slot not poisoned")
            .as_ref()
            .map(Arc::clone)
    }

    fn lane(&self) -> Option<Arc<GuestLane>> {
        self.lane.lock().expect("lane slot not poisoned").clone()
    }

    fn release_component(&self) {
        self.cached
            .lock()
            .expect("cached component not poisoned")
            .release();
    }

    /// Tear down `failed` after one of its calls ended in `error`, a
    /// [`GuestCallFailed`]: wasmtime poisoned the store, so every later
    /// call into it would fail. Returns whether this call did the
    /// teardown; `false` means `failed` was no longer the slot's instance
    /// (a disable, another crash or a newer instance got there first) and
    /// nothing happened.
    ///
    /// Taking the instance out of the slot is what decides who tears
    /// down, so a crash and a disable at the same moment tear down once.
    /// The guest's own `disable()` is not called: it would fail on the
    /// poisoned store.
    fn quarantine(&self, failed: &Arc<WasmGadgetInstance>, error: &anyhow::Error) -> bool {
        let failed_call = error
            .chain()
            .find_map(|link| link.downcast_ref::<GuestCallFailed>());

        // A call that only found the store poisoned by an earlier failure
        // is not the crash. The call that poisoned it owns the failure: a
        // trap in `enable()`, for one, is a failed start that `enable()`
        // reports itself, and the search that waited behind it must not
        // turn it into a crash.
        if failed_call.is_some_and(|call| call.trap() == Some(wasmtime::Trap::CannotEnterComponent))
        {
            return false;
        }

        {
            let mut stored = self.instance.lock().expect("instance slot not poisoned");
            if !stored
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, failed))
            {
                return false;
            }
            *stored = None;
            self.drop_lane(EndReason::Crashed);
            self.crashed.store(true, Ordering::Relaxed);

            // Stopped while the instance lock is held, so a new scheduler
            // that a re-enable spawns afterwards is not stopped with it.
            self.stop_scheduler();
        }

        failed.retire_slow_report(CRASHED_RESOLVED);
        failed.clear_caps();
        self.release_component();

        let (cause, trap) = match failed_call {
            Some(failed_call) => (
                failed_call.to_string(),
                format!("{:#}", failed_call.cause()),
            ),
            None => (format!("{error:#}"), format!("{error:?}")),
        };
        let turned_off = self
            .crash_hook
            .get()
            .is_some_and(|hook| hook(cause.clone()));
        if turned_off {
            torchsnap_console::record!(
                self.console,
                Error,
                "gadget.crash",
                cause = cause,
                trap = trap;
                "{} crashed and was turned off",
                self.gadget_name
            );
        } else {
            torchsnap_console::record!(
                self.console,
                Error,
                "gadget.crash",
                cause = cause,
                trap = trap;
                "{} crashed",
                self.gadget_name
            );
        }
        true
    }

    /// Marks a skipped search as owed. The skip may come right after the
    /// end it waited for has looked for owed searches, so when `still_busy`
    /// says that end is past, the skip asks for the search itself.
    fn owe_search(&self, still_busy: impl FnOnce() -> bool) {
        self.search_owed.store(true, Ordering::SeqCst);
        if !still_busy() {
            self.pay_owed_search();
        }
    }

    /// Asks the host to search the gadget again when a skipped search is
    /// owed, once per skip run.
    fn pay_owed_search(&self) {
        if self.search_owed.swap(false, Ordering::SeqCst) {
            self.honour(None, vec![torchsnap_gadget_ui::Effect::RerunQuery]);
        }
    }

    /// Signal the running scheduler to stop and abort its tokio task.
    ///
    /// `JoinHandle::abort()` only takes effect at the next `await` point,
    /// which for the scheduler is the next `tokio::time::sleep`. The
    /// shutdown flag is the co-operative early exit: the loop checks it at
    /// the top of every iteration and right before each `run_task`, so a
    /// guest call in flight finishes and the next one is suppressed even
    /// before `abort()` takes hold.
    fn stop_scheduler(&self) {
        self.scheduler_shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.scheduler_handle.lock().expect("not poisoned").take() {
            handle.abort();
        }
    }
}

impl SlotLinks for InstanceSlot {
    fn guest_failed(&self, instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error) {
        self.quarantine(instance, error);
    }

    fn honour(
        &self,
        stamp: Option<torchsnap_host_api::user_stamp::UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    ) {
        match self.effect_sink.get() {
            Some(sink) => sink.apply(&self.gadget_id, stamp, effects),
            None => torchsnap_console::record!(
                self.console,
                Debug,
                "gadget.effect",
                count = effects.len() as u64;
                "No launcher channel for {} effect(s) of a background call",
                effects.len()
            ),
        }
    }
}

/// Checks the prefixes a gadget describes at start: their shape, and for a
/// gadget that does not ship with the app that none starts with a prefix
/// of one that does.
fn check_described_prefixes(
    described: &[String],
    context: Option<&PrefixContext>,
) -> Result<(), prefix_rules::PrefixProblem> {
    prefix_rules::check_shape(described)?;
    if let Some(PrefixContext::Other(bundled)) = context {
        prefix_rules::check_against_bundled(described, bundled)?;
    }
    Ok(())
}

/// A task definition with its cron schedule already parsed.
struct ParsedTask {
    id: String,
    schedule: Schedule,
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
    ) -> anyhow::Result<Vec<torchsnap_caps::CapRequest>> {
        use anyhow::Context;
        use torchsnap_caps::CapRequest;

        let mut requests = Vec::new();

        if let Some(perms) = &manifest.permissions {
            // Parameterized caps — subsection presence = requested.
            if let Some(opener) = &perms.opener {
                requests.push(opener.clone().into());
            }
            if let Some(http) = &perms.http {
                requests.push(http.clone().into());
            }
            if let Some(fs) = &perms.filesystem {
                requests.push(fs.clone().into());
            }
            if !perms.command.is_empty() {
                requests.push(perms.command.clone().into());
            }

            // Boolean caps — explicitly opt-in.
            if perms.website_metadata {
                requests.push(CapRequest::WebsiteMetadata);
            }
            if perms.clipboard {
                requests.push(CapRequest::Clipboard);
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
                config: torchsnap_caps::SqlStorageConfig {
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
    fn with_migration_timers(mut self, timers: Arc<dyn super::runtime::lane::Timers>) -> Self {
        self.migration_notices.timers = timers;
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
    /// from the disk cache) on first `acquire()`, which is
    /// triggered by `ensure_instance()` during `enable()`.
    pub fn new(
        manifest: Manifest,
        runtime: Arc<WasmRuntime>,
        log: Log,
        source: Arc<dyn GadgetSource + Send + Sync>,
        app_data_dir: &std::path::Path,
        caps: Arc<torchsnap_caps::ProvisionedCaps>,
    ) -> anyhow::Result<Self> {
        use anyhow::Context;

        let gadget_id = manifest.gadget.id.as_str().to_string();
        let console = log.for_gadget(&gadget_id);

        let gadget_data = app_data_dir.join("gadget-home").join(gadget_id.as_str());

        // Pre-parse every `[schedules.<id>]` cron expression.
        let parsed_tasks = manifest
            .schedules
            .iter()
            .map(|(id, definition)| {
                let normalized = format!("0 {} *", definition.cron);
                let schedule = Schedule::from_str(&normalized).with_context(|| {
                    format!(
                        "internal: parsing pre-validated cron schedule `{}` for schedule `{id}`",
                        definition.cron
                    )
                })?;
                Ok(ParsedTask {
                    id: id.clone(),
                    schedule,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        // SqlConfig tracks whether SQL storage was configured,
        // used by test helpers that verify SQL lifecycle.
        let sql_config = match manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
            None => SqlConfig::None,
            Some(_) => SqlConfig::Configured {
                db_path: gadget_data.join("sql").join("storage.sqlite3"),
                migrations: Arc::new(vec![]),
            },
        };

        let cached = CachedComponent::new(runtime, log, Arc::clone(&source), gadget_data.clone());

        let app_icon_resolver = caps
            .icon_cache
            .as_ref()
            .map(|cache| torchsnap_images::icons::AppIconResolver::new(Arc::clone(cache)));

        let ui_repairs = Arc::new(Mutex::default());
        let slot = Arc::new(InstanceSlot {
            gadget_id: gadget_id.clone(),
            session_ids: Arc::new(AtomicU64::new(0)),
            view_icons: caps
                .icon_cache
                .as_ref()
                .map(|cache| torchsnap_images::icons::AppIconResolver::new(Arc::clone(cache))),
            ui_repairs: Arc::clone(&ui_repairs),
            view_files: Arc::clone(&source),
            gadget_name: manifest.gadget.name.clone(),
            cached: Mutex::new(cached),
            instance: Mutex::new(None),
            caps: Arc::clone(&caps),
            console: console.clone(),
            crashed: AtomicBool::new(false),
            scheduler_handle: Mutex::new(None),
            scheduler_shutdown: Arc::new(AtomicBool::new(false)),
            crash_hook: std::sync::OnceLock::new(),
            host_notes: std::sync::OnceLock::new(),
            effect_sink: std::sync::OnceLock::new(),
            request_ids: Arc::new(AtomicU64::new(0)),
            lane: Mutex::new(None),
            prefixes: std::sync::RwLock::new(Arc::from([])),
            views: std::sync::RwLock::new(Arc::from([])),
            published: std::sync::RwLock::new(None),
            starting: AtomicBool::new(false),
            abort_requested: Arc::new(AtomicBool::new(false)),
            search_owed: AtomicBool::new(false),
            start_failed: AtomicBool::new(false),
            #[cfg(test)]
            built_tables: Mutex::new(Vec::new()),
            #[cfg(test)]
            instantiating: Mutex::new(None),
        });

        Ok(Self {
            manifest,
            prefix_context: None,
            gadget_id,
            slot,
            sql_config,
            gadget_source: source,
            app_icon_resolver,
            ui_repairs,
            console,
            parsed_tasks,
            teardown_times: TeardownTimes::default(),
            busy_times: BusyTimes::default(),
            migration_notices: MigrationNotices::default(),
            #[cfg(test)]
            before_instance: Mutex::new(None),
            #[cfg(test)]
            after_start: Mutex::new(None),
            #[cfg(test)]
            after_guest_start: Mutex::new(None),
        })
    }

    /// Return a clone of the live instance, creating one
    /// via `runtime.instantiate` if the slot is empty.
    fn ensure_instance(&self) -> anyhow::Result<Arc<WasmGadgetInstance>> {
        self.slot.ensure_instance()
    }

    /// Take the instance out of the slot. The caller must
    /// drop every other `Arc` clone (notably the scheduler
    /// task's) before the underlying `Store` can be freed.
    fn take_instance(&self) -> Option<Arc<WasmGadgetInstance>> {
        self.slot.take_instance()
    }

    /// Spawn the per-gadget scheduler tokio task that walks
    /// every `[schedules.<id>]` table, sleeps until the earliest
    /// next fire across all of them, and queues the due task's
    /// `scheduled` event for `gadget-events.update`.
    ///
    /// The `instance` argument is passed in by
    /// `Gadget::enable` from the already-cloned `Arc` it
    /// holds — the scheduler task needs its own clone so
    /// it can keep the instance alive for as long as the
    /// task is running, independent of the bridge's
    /// instance slot.
    ///
    /// Gadgets without `[schedules]` get nothing — no tokio
    /// task is spawned at all, so the cost is zero for
    /// gadgets that don't use the API.
    fn spawn_scheduler(&self, instance: Arc<WasmGadgetInstance>) {
        if self.parsed_tasks.is_empty() {
            return;
        }

        // A call that crashed the instance while its `enable()` still ran
        // took it out of the slot. A scheduler started now would keep the
        // poisoned store alive until its first fire, which can be a day
        // away. The lock is held until the handle is stored, so a crash
        // cannot slip in between the check and the spawn; the order is
        // always instance slot first, scheduler handle second.
        let stored = self
            .slot
            .instance
            .lock()
            .expect("instance slot not poisoned");
        if !stored
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &instance))
        {
            return;
        }

        // Reset the shutdown flag — a previous disable
        // cycle would have set it to true. Without this
        // reset, the freshly-spawned scheduler would exit
        // immediately on its first iteration.
        self.slot.scheduler_shutdown.store(false, Ordering::Relaxed);

        // Snapshot what the scheduler loop needs into Send
        // clones — the parsed schedules, the log sender,
        // the shutdown flag, and a gadget id for log
        // tagging.
        let shutdown = Arc::clone(&self.slot.scheduler_shutdown);
        let schedules: Vec<(String, Schedule)> = self
            .parsed_tasks
            .iter()
            .map(|t| (t.id.clone(), t.schedule.clone()))
            .collect();

        let slot_for_task = Arc::clone(&self.slot);
        let handle = torchsnap_base::runtime::spawn(async move {
            scheduler_loop(slot_for_task, schedules, shutdown).await;
        });

        let mut slot = self.slot.scheduler_handle.lock().expect("not poisoned");
        // If a previous scheduler is somehow still running
        // (re-enable without disable in between), abort it
        // before installing the new one to avoid duplicate
        // fires.
        if let Some(prev) = slot.take() {
            prev.abort();
        }
        *slot = Some(handle);
        drop(stored);
    }

    /// Signal the running scheduler to stop and abort the
    /// tokio task. Called from `disable()`.
    ///
    /// `JoinHandle::abort()` only takes effect at the next
    /// `await` point — for the scheduler that's the next
    /// `tokio::time::sleep`. The shutdown flag is the
    /// co-operative early-exit path: the loop checks it
    /// both at the top of every iteration and immediately
    /// before each `run_task` call, so an in-flight
    /// guest call finishes cleanly and the next would-be
    /// invocation is suppressed even if `abort()` hasn't
    /// taken hold yet.
    fn stop_scheduler(&self) {
        self.slot.stop_scheduler();
    }
}

// =========================================================
// Per-gadget scheduler loop
//
// Sequential by construction: a single tokio task walks
// every `[schedules.<id>]` table, sleeps until the earliest next
// fire across all of them, and queues the due task's
// `scheduled` event for `gadget-events.update`. The wasmtime store mutex
// already serializes guest calls, so spawning N tokio tasks
// for N schedules would pay tokio overhead for zero added
// concurrency.
//
// Re-querying every iteration handles clock jumps,
// laptop sleep/wake, and DST naturally — no manual time
// math.
// =========================================================

async fn scheduler_loop(
    slot: Arc<InstanceSlot>,
    schedules: Vec<(String, Schedule)>,
    shutdown: Arc<AtomicBool>,
) {
    loop {
        // Top-of-iteration shutdown check. Exits cleanly
        // if `stop_scheduler` set the flag while we were
        // sleeping or after a long-running guest call.
        if shutdown.load(Ordering::Relaxed) {
            return;
        }

        // Snapshot the next-fire time for every task
        // relative to "now" at the top of this iteration.
        // Sleeping past those snapshots tells us
        // unambiguously which tasks should fire after the
        // wake — comparing against re-queried `upcoming`
        // results would skip everything because cron
        // returns *future* fires only.
        let now = Utc::now();
        let next_fires: Vec<(usize, chrono::DateTime<Utc>)> = schedules
            .iter()
            .enumerate()
            .filter_map(|(i, (_, sched))| sched.after(&now).next().map(|t| (i, t)))
            .collect();

        let Some(earliest) = next_fires.iter().map(|(_, t)| *t).min() else {
            // No schedules left to fire (e.g. every cron
            // expression has exhausted itself, which the
            // `cron` crate doesn't actually do — but be
            // defensive).
            return;
        };

        let delta = (earliest - now).to_std().unwrap_or_default();
        if !delta.is_zero() {
            tokio::time::sleep(delta).await;
        }

        // Fire every task whose snapshotted next-fire
        // matched the earliest. Multiple tasks can share
        // the same fire time (e.g. `0 * * * *` and
        // `*/30 * * * *` both at :00) — they run back-to-
        // back in manifest declaration order.
        for (i, fire) in &next_fires {
            if *fire != earliest {
                continue;
            }

            // Per-task shutdown check. Catches the race
            // where `stop_scheduler` set the flag while
            // we were inside the previous task's guest
            // call (which holds the wasmtime store mutex
            // and can't be interrupted by `JoinHandle::abort`).
            if shutdown.load(Ordering::Relaxed) {
                return;
            }

            let (id, _) = &schedules[*i];

            if fire_task(&slot, id).is_break() {
                return;
            }
        }
    }
}

/// Queue one due task on the gadget's lane. The scheduler does not wait for
/// the guest, so a slow task delays nothing but itself. A gadget that has no
/// lane any more (turned off, crashed) ends the scheduler: no later fire
/// could enter it.
fn fire_task(slot: &InstanceSlot, task_id: &str) -> ControlFlow<()> {
    let Some(lane) = slot.lane() else {
        return ControlFlow::Break(());
    };
    lane.enqueue(Queued {
        event: Event::Scheduled(task_id.to_owned()),
        stamp: None,
    });
    ControlFlow::Continue(())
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
    pub fn host_notes(&self) -> Option<&torchsnap_host_api::gadget_status::HostNotes> {
        self.slot.host_notes.get()
    }

    /// Write a record about this gadget for a bridge-level event
    /// that the instance's own call records do not cover.
    fn log(&self, level: Level, target: &'static str, message: String) {
        self.console.write(level, target, message, Vec::new(), None);
    }

    /// Write a `gadget.ui` record about a tree of a search answer. A
    /// repair record is held back inside the limiter's window; a refusal
    /// is always written, since it is the only trace of what the user
    /// did not get to see.
    fn log_ui_record(&self, record: String) {
        let is_repair = record.starts_with(super::ui_tree::REPAIR_RECORD_PREFIX);
        if is_repair
            && !self
                .ui_repairs
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .allow(std::time::Instant::now())
        {
            return;
        }
        self.log(Level::Warn, "gadget.ui", record);
    }

    /// The error that tells the user about a gadget API mismatch. The
    /// developer's wording goes to the log.
    fn api_mismatch_error(&self, mismatch: &api::ApiMismatch) -> anyhow::Error {
        self.log(Level::Warn, "gadget.enable", mismatch.to_string());
        anyhow::anyhow!(mismatch.user_message(&self.manifest.gadget.name))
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
        stamp: Option<torchsnap_host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<GadgetUpdate> {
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
            LaneError::Closed => anyhow::anyhow!("the gadget was turned off"),
            LaneError::NotStarted => anyhow::anyhow!("the gadget did not answer in time"),
            // The call goes on, and its answer still reaches the launcher as
            // a background call's would.
            LaneError::NoAnswer => anyhow::anyhow!("the gadget is still working on it"),
            LaneError::Panicked => anyhow::anyhow!("the gadget's call failed in the host"),
        }
    }

    fn start_up(&self) -> anyhow::Result<()> {
        // Settings show the error under the gadget's switch (ADR 63). The
        // user gets what they can do about it, and the versions go to the
        // log for the gadget's developer.
        self.manifest
            .check_gadget_api()
            .map_err(|mismatch| self.api_mismatch_error(&mismatch))?;

        #[cfg(test)]
        if let Some(hook) = &*self.before_instance.lock().expect("not poisoned") {
            hook(self);
        }

        // A start cut before its database opens leaves the database alone:
        // the migrations of a gadget the user no longer wants do not run.
        if self.slot.abort_requested.load(Ordering::SeqCst) {
            anyhow::bail!(TURNED_OFF_WHILE_STARTING);
        }

        // The database opens here, on the thread that starts the gadget,
        // rather than when the app loads its gadgets: a gadget that is off
        // opens nothing, and its migrations never hold up the app's start.
        // Each instance gets a connection of its own, which `clear_caps`
        // closes when the instance ends. A cut of the start ends the
        // migrations as it ends a statement of a call.
        let database = match &self.slot.caps.sql_storage {
            Some(cap) => match self.open_database(cap) {
                Ok(database) => Some(database),
                Err(_) if self.slot.abort_requested.load(Ordering::SeqCst) => {
                    anyhow::bail!(TURNED_OFF_WHILE_STARTING);
                }
                Err(error) => {
                    let error = error.context("open the gadget's database");
                    self.log(Level::Error, "gadget.enable", format!("{error:#}"));
                    return Err(error);
                }
            },
            None => None,
        };

        // `gadget.compile` writes the error when preparing fails.
        let instance = self.ensure_instance().map_err(|error| {
            // A component without `api` that was built for another WIT
            // version fails to link. The error names the version.
            // The interface gate reports another API as a typed error; a
            // component the gate let through can still fail to link.
            let mismatch = error
                .downcast_ref::<api::ApiMismatch>()
                .cloned()
                .or_else(|| api::from_linker_error(&format!("{error:#}")));
            match mismatch {
                Some(mismatch) => self.api_mismatch_error(&mismatch),
                None => error,
            }
        })?;

        if self.slot.abort_requested.load(Ordering::SeqCst) {
            self.slot.fail_start(instance, false);
            anyhow::bail!(TURNED_OFF_WHILE_STARTING);
        }

        if let Err(error) = instance.exports.check_manifest(&self.manifest) {
            self.slot.fail_start(instance, false);
            return Err(error);
        }

        instance.set_gadget_source(Arc::clone(&self.gadget_source));
        if let Some(database) = database {
            instance.set_sql_storage(database);
        }

        // The instance wrote the `gadget.enable` record, an Error
        // when the guest failed.
        if let Err(e) = instance.enable() {
            self.slot.fail_start(instance, false);
            return Err(e);
        }

        #[cfg(test)]
        if let Some(hook) = &*self.after_guest_start.lock().expect("not poisoned") {
            hook(self);
        }

        // A cut that stopped the instance makes every later guest call of
        // the start a trap, so the start ends at the next look here. The
        // lane opens only after the last look, so no queued job reaches a
        // stopped instance through it.
        self.undo_if_cut(&instance)?;
        let wake = match self.finish_start(&instance) {
            Ok(wake) => wake,
            Err(error) => {
                let healthy = !is_guest_call_failure(&error);
                self.slot.fail_start(instance, healthy);
                return Err(error);
            }
        };
        self.undo_if_cut(&instance)?;
        if let Some(lane) = self.slot.lane() {
            if wake {
                lane.request_wake();
            }
            lane.open();
        }

        self.spawn_scheduler(instance);

        #[cfg(test)]
        if let Some(hook) = &*self.after_start.lock().expect("not poisoned") {
            hook(self);
        }

        Ok(())
    }

    /// Ends the start when a cut asked for it: the start is undone, with
    /// the guest's `disable` only when the cut did not stop the instance.
    fn undo_if_cut(&self, instance: &Arc<WasmGadgetInstance>) -> anyhow::Result<()> {
        if !self.slot.abort_requested.load(Ordering::SeqCst) {
            return Ok(());
        }
        let aborted = instance.is_aborted();
        self.slot.fail_start(Arc::clone(instance), !aborted);
        anyhow::bail!(TURNED_OFF_WHILE_STARTING)
    }

    /// Opens the gadget's database and runs its migrations, which can take
    /// minutes on a large database. While the open still runs, the console
    /// says so every so often; once it is over, and only if it said so, it
    /// says how it ended.
    fn open_database(
        &self,
        cap: &torchsnap_caps::SqlStorageCap,
    ) -> anyhow::Result<torchsnap_storage::GuestDatabase> {
        let watch = Arc::new(MigrationWatch {
            started: std::time::Instant::now(),
            every: self.migration_notices.every,
            timers: Arc::clone(&self.migration_notices.timers),
            console: self.console.clone(),
            gadget_name: self.manifest.gadget.name.clone(),
            state: Mutex::default(),
        });
        watch.arm(self.migration_notices.first);
        // Ends the records however the open ends, an unwinding one included,
        // so no timer goes on re-arming for an open that is gone.
        let _ended = MigrationWatchEnd(Arc::clone(&watch));
        let opened = cap.open_cut_by(Some(&self.slot.abort_requested));
        watch.finish(&opened, self.slot.abort_requested.load(Ordering::SeqCst));
        opened
    }

    /// What follows the guest's `start`: the gadget describes itself, the
    /// host checks the prefixes it describes, and the gadget answers its
    /// first update (which carries what `start` and its first tasks asked
    /// for). Returns whether the gadget wants to be called again; the
    /// caller opens the lane for what queued meanwhile.
    ///
    /// A component without `query` cannot describe itself, so it claims no
    /// prefix.
    fn finish_start(&self, instance: &Arc<WasmGadgetInstance>) -> anyhow::Result<bool> {
        let described = if instance.exports.query.is_some() {
            instance
                .describe()
                .context("ask the gadget to describe itself")?
                .prefixes
        } else {
            Vec::new()
        };
        check_described_prefixes(&described, self.prefix_context.as_ref())
            .context("check the prefixes the gadget describes")?;
        // A component without `ui` has no views.
        let views: Vec<ViewInfo> = if instance.exports.ui.is_some() {
            instance
                .ui_describe()
                .context("ask the gadget to describe its views")?
                .into_iter()
                .map(|info| {
                    ViewInfo::new(info.name, info.prefix, info.record_frecency)
                        .with_title(prefix_rules::shown_view_title(info.title))
                })
                .collect()
        } else {
            Vec::new()
        };
        prefix_rules::check_views(&described, &views, self.prefix_context.as_ref())
            .context("check the views the gadget describes")?;
        *self.slot.prefixes.write().expect("prefixes not poisoned") = Arc::from(described);
        *self.slot.views.write().expect("views not poisoned") = Arc::from(views);

        let mut wake = false;
        let lane = self.slot.lane();
        if instance.exports.gadget_events.is_some() {
            let update = instance
                .update(&[])
                .context("ask the gadget for its first update")?
                .map_err(|message| {
                    anyhow::anyhow!("the gadget's first update failed: {message}")
                })?;
            wake = update.wake_gadget;
            if let Some(lane) = &lane {
                lane.target().settle(&[], &Ok(update));
            }
        }
        Ok(wake)
    }

    /// Tear the gadget down when `result` is the failure of a guest call.
    /// Wasmtime poisons the store on such a failure, so the instance
    /// could not be entered again. `InstanceSlot::quarantine` tears down
    /// only the instance the slot still holds, so a stale call does not
    /// touch a newer instance or its scheduler.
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
    fn id(&self) -> &str {
        self.manifest.gadget.id.as_str()
    }

    fn settings_page(&self) -> Option<torchsnap_settings::page::SettingsPage> {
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
        self.slot.abort_requested.store(false, Ordering::SeqCst);
        self.slot.start_failed.store(false, Ordering::SeqCst);
        self.slot.starting.store(true, Ordering::SeqCst);
        let started = self.start_up();
        // Set before `starting` goes, so a call in between finds one of the
        // two and is taken as expected.
        if started.is_err() {
            self.slot.start_failed.store(true, Ordering::SeqCst);
        }
        self.slot.starting.store(false, Ordering::SeqCst);
        if started.is_err() {
            // A gadget that did not start has no answer to give.
            self.slot.search_owed.store(false, Ordering::SeqCst);
        }
        started?;

        // A cut that saw `starting` set may have stopped the instance after
        // the start's last guest call: its abort is permanent, so the next
        // call that runs past an epoch tick, runs SQL or waits in an import
        // would trap and count as a crash. `abort_start` stores the flag
        // before it reads `starting`, and `starting` is cleared above before
        // the flag is read here, so every such cut is seen. The read can
        // also see a cut that came after `starting` was cleared and did not
        // stop the instance; that start is undone too, with the guest's
        // `disable`. For a switch-off the queued off then finds the gadget
        // not running; a coalesced off-then-on costs one more start.
        //
        // `start_up` looked for a cut after the guest's `start` and before
        // the lane opened, so this catches only a cut in its last steps. Not
        // covered: a direct call (a search) that reaches the stopped
        // instance between that cut and `take_instance` below traps and
        // counts as a crash, and a cut that fetched the instance before it
        // was taken can still cut the guest's `disable` (a failure record,
        // no crash).
        if self.slot.abort_requested.load(Ordering::SeqCst) {
            self.slot.start_failed.store(true, Ordering::SeqCst);
            // An empty slot means a crash or a disable took the instance
            // already, and there is nothing left to undo.
            if let Some(instance) = self.current_instance() {
                let aborted = instance.is_aborted();
                self.slot.fail_start(instance, !aborted);
            }
            anyhow::bail!(TURNED_OFF_WHILE_STARTING);
        }
        // The searches skipped while the gadget started: it can answer them
        // now.
        self.slot.pay_owed_search();
        Ok(())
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
        self.stop_scheduler();
        if let Some(lane) = self.slot.lane() {
            lane.close_with(EndReason::Disabled);
        }
    }

    fn disable(&self) {
        self.disable_by(std::time::Instant::now() + self.teardown_times.idle_wait);
    }

    fn disable_by(&self, deadline: std::time::Instant) {
        self.stop_scheduler();

        // Out of the slot first: a call that the cut stops below is then
        // not the crash of the instance the slot holds.
        let lane = self.slot.lane();
        let Some(instance) = self.take_instance() else {
            return;
        };

        // A direct call (a search, a shortcut) is no job of the lane, so
        // the instance is asked as well.
        let quiet = |limit: std::time::Duration| {
            let until = std::time::Instant::now() + limit;
            let lane_idle = lane.as_ref().is_none_or(|lane| lane.wait_idle(limit));
            let calls_over =
                instance.wait_no_calls(until.saturating_duration_since(std::time::Instant::now()));
            lane_idle && calls_over
        };
        let mut stopped = true;
        // A call that has run this long will not end in the few seconds a
        // quit would wait for it, whether a lane call or a direct one.
        let wait = if instance
            .running_for()
            .is_some_and(|spent| spent > self.busy_times.cut_at_once)
        {
            std::time::Duration::ZERO
        } else {
            self.teardown_times
                .idle_wait
                .min(deadline.saturating_duration_since(std::time::Instant::now()))
        };
        if !quiet(wait) {
            stopped = false;
            instance.abort();
            stopped = quiet(self.teardown_times.abort_wait) && stopped;
        }

        if stopped {
            // The lane closed when the instance left the slot, so its views
            // hear their `close` here, straight on the instance, before the
            // gadget's own `disable`.
            for session in lane
                .as_ref()
                .map(|lane| lane.take_owed_closes())
                .unwrap_or_default()
            {
                // A close that fails left a record; one that trapped
                // poisoned the store, and the next call says so.
                if instance
                    .ui_close(session, crate::runtime::limits::CallClass::Teardown)
                    .is_err()
                {
                    break;
                }
            }
            torchsnap_base::best_effort::discard(
                instance.disable(),
                "the instance records its own failures in the console",
            );
            instance.clear_caps();
        } else {
            self.log(
                Level::Warn,
                "gadget.disable",
                format!(
                    "{} did not stop in time and was turned off",
                    self.manifest.gadget.name
                ),
            );
            // A call that ignored the cut still holds the store, and
            // clearing the capabilities waits for it. The thread that
            // waits is left behind when the wait is over.
            let (done, finished) = std::sync::mpsc::channel();
            let stuck = Arc::clone(&instance);
            std::thread::spawn(move || {
                stuck.clear_caps();
                torchsnap_base::best_effort::discard(done.send(()), "the disable gave up waiting");
            });
            torchsnap_base::best_effort::discard(
                finished.recv_timeout(self.teardown_times.abort_wait),
                "a stuck call keeps the capabilities until it ends",
            );
        }

        self.slot.release_component();
    }

    fn stats(
        &self,
        item: &str,
    ) -> anyhow::Result<Vec<torchsnap_host_api::gadget_contract::StatLine>> {
        let (Some(instance), Some(lane)) = (self.current_instance(), self.slot.lane()) else {
            self.log_dispatched_while_disabled("stats()");
            anyhow::bail!("stats() called on disabled gadget");
        };
        let tree = lane
            .run_stats(item, instance.answer_wait())
            .map_err(|error| self.lane_failure("stats", error))?;
        let (rows, repaired) =
            crate::ui_tree::convert_stats(torchsnap_gadget_ui::wire::TreeJson::from_json(tree))
                .map_err(|message| anyhow::anyhow!("{message}"))?;
        if let Some(repaired) = repaired {
            torchsnap_console::record!(
                self.console,
                Warn,
                "gadget.stats",
                item = item;
                "{repaired}"
            );
        }
        Ok(rows)
    }

    /// The text of the first `show-message` is the failure the action
    /// reports. A problem report and a request to search again go to the
    /// host as the effects of a call with no user stamp. The other effects
    /// have no place on a settings page.
    fn settings_action(
        &self,
        item: &str,
    ) -> anyhow::Result<torchsnap_host_api::gadget_contract::SettingsActionReply> {
        let update = self.run_alone(
            "settings_action",
            Event::SettingsAction(item.to_owned()),
            None,
        )?;
        let judged = judge_settings_action(outcome_of(update.effects, &self.console).effects);
        for (name, count) in &judged.dropped {
            torchsnap_console::record!(
                self.console,
                Warn,
                "gadget.effect",
                effect = *name,
                count = *count as u64;
                "Dropped {count} {name} effect(s) of a settings action: they have no meaning there"
            );
        }
        if !judged.honoured.is_empty() {
            self.slot.honour(None, judged.honoured);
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
        Ok(torchsnap_host_api::gadget_contract::SettingsActionReply { message })
    }

    fn set_crash_hook(&self, hook: torchsnap_host_api::gadget_contract::CrashHook) {
        torchsnap_base::best_effort::discard(
            self.slot.crash_hook.set(hook),
            "the host installs one hook per gadget; a second install is ignored",
        );
    }

    /// Keeps the handle for the bridge's own host code and hands it to
    /// the gadget's SQL storage, which notes a worker that outlives a call.
    fn set_host_notes(&self, notes: torchsnap_host_api::gadget_status::HostNotes) {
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
        sink: Arc<dyn torchsnap_host_api::gadget_contract::GadgetEffectSink>,
    ) {
        torchsnap_base::best_effort::discard(
            self.slot.effect_sink.set(sink),
            "the host installs one sink per gadget; a second install is ignored",
        );
    }

    fn setting_changed(&self, key: &str, value: serde_json::Value) {
        // The host's CoalescingDispatcher (ADR 0026) has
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

    /// Sends the press to the guest's `gadget-events.update` (ADR 77) and
    /// returns the effects it answers with.
    fn handle_shortcut(&self, shortcut_id: &str) -> anyhow::Result<NativeOutcome> {
        self.handle_shortcut_stamped(shortcut_id, None)
    }

    fn handle_shortcut_stamped(
        &self,
        shortcut_id: &str,
        stamp: Option<torchsnap_host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let update = self.run_alone(
            "handle_shortcut",
            Event::Shortcut(shortcut_id.to_owned()),
            stamp,
        )?;
        Ok(outcome_of(update.effects, &self.console))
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

    fn view_sessions(&self) -> Option<Arc<dyn ViewSessions>> {
        self.slot.lane().map(|lane| lane as Arc<dyn ViewSessions>)
    }
}

/// The component's command strings pass through unchanged: the
/// component encoded them in `search()` and decodes them itself when
/// `gadget-events.update` hands one back as an `action` event.
impl ErasedSearch for WasmGadgetBridge {
    /// The list the running instance published, read without a guest
    /// call, the instance lock or the store lock, so it answers at once
    /// while a lane call runs or a start builds its instance. A gadget that
    /// is not running has no list.
    fn entries(&self) -> Vec<CatalogEntry> {
        let Some(catalog) = self
            .slot
            .published
            .read()
            .expect("catalog slot not poisoned")
            .clone()
        else {
            return Vec::new();
        };
        let resolver = self
            .app_icon_resolver
            .as_ref()
            .map(|r| r as &dyn torchsnap_images::icons::ResolveAppIcon);
        catalog
            .snapshot(|entries| {
                super::bindings::resolve_catalog_entries_asset_icons(
                    entries,
                    &self.gadget_id,
                    resolver,
                )
            })
            .to_vec()
    }

    fn execute(&self, command: &str) -> anyhow::Result<NativeOutcome> {
        self.execute_stamped(command, None)
    }

    fn execute_stamped(
        &self,
        command: &str,
        stamp: Option<torchsnap_host_api::user_stamp::UserStamp>,
    ) -> anyhow::Result<NativeOutcome> {
        let update = self.run_alone("execute", Event::Action(command.to_owned()), stamp)?;
        Ok(outcome_of(update.effects, &self.console))
    }

    fn search(&self, query: &str, matched_prefix: Option<&str>) -> Option<GadgetResponse> {
        self.search_ordered(query, matched_prefix, SearchOrder::Latest)
    }

    fn search_ordered(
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
                let mut converted = super::ui_tree::convert_answer(
                    answer,
                    &self.gadget_id,
                    self.inline_permitted(),
                    self.app_icon_resolver
                        .as_ref()
                        .map(|r| r as &dyn torchsnap_images::icons::ResolveAppIcon),
                );
                // The package files of an inline view come through the
                // intake of the instance's views, so a search and a view
                // share its cache and the files it could not read.
                let lane = self.slot.lane();
                super::ui_tree::complete_inline(
                    &mut converted.response,
                    lane.as_ref().map(|lane| &lane.target().views().images),
                    &mut converted.warnings,
                );
                for warning in converted.warnings {
                    self.log(Level::Warn, "gadget.search", warning);
                }
                for record in converted.ui_records {
                    self.log_ui_record(record);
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
        self.app_icon_resolver.is_some()
    }
}

#[cfg(test)]
#[path = "hostile_tests.rs"]
mod hostile_tests;

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
