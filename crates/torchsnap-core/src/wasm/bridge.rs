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

use crate::commands::types::{CatalogEntry, GadgetResponse, NativeOutcome};
use crate::entry_store::SearchOrder;
use crate::gadgets::{ErasedSearch, Gadget, GadgetShortcut};
use crate::settings::SettingsInit;
use crate::settings::page::SHORTCUT_KEY_PREFIX;

use super::logging::channel::LogContext;
use super::manifest::prefix_rules::{self, PrefixContext};
use super::manifest::{Manifest, api};
use crate::console::{Level, Log};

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
use super::source::GadgetSource;
use crate::views::{EndReason, ViewSessions};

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
    app_icon_resolver: Option<crate::icons::AppIconResolver>,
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
        crate::record!(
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
    fn finish(&self, opened: &anyhow::Result<crate::storage::GuestDatabase>, cut: bool) {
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
            Ok(_) => crate::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "The database of {name} opened after {took:.1} s"
            ),
            Err(_) if cut => crate::record!(
                self.console,
                Info,
                "gadget.cap.sql";
                "Stopped the migrations of {name} after {took:.1} s: the gadget was turned off"
            ),
            Err(error) => crate::record!(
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
    view_icons: Option<crate::icons::AppIconResolver>,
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
    caps: Arc<crate::caps::ProvisionedCaps>,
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
    crash_hook: std::sync::OnceLock<crate::gadgets::CrashHook>,
    /// The host's notes about the gadget, for host code of its runtime.
    host_notes: std::sync::OnceLock<crate::gadget_status::HostNotes>,
    /// Where the effects of the gadget's background calls go.
    effect_sink: std::sync::OnceLock<Arc<dyn crate::gadgets::GadgetEffectSink>>,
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
            crate::best_effort::discard(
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
            crate::record!(
                self.console,
                Error,
                "gadget.crash",
                cause = cause,
                trap = trap;
                "{} crashed and was turned off",
                self.gadget_name
            );
        } else {
            crate::record!(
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
        stamp: Option<crate::gadgets::UserStamp>,
        effects: Vec<torchsnap_gadget_ui::Effect>,
    ) {
        match self.effect_sink.get() {
            Some(sink) => sink.apply(&self.gadget_id, stamp, effects),
            None => crate::record!(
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
    ) -> anyhow::Result<Vec<crate::caps::CapRequest>> {
        use crate::caps::CapRequest;
        use anyhow::Context;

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
                config: crate::caps::SqlStorageConfig {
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
        log_ctx: LogContext,
        source: Arc<dyn GadgetSource + Send + Sync>,
        app_data_dir: &std::path::Path,
        caps: Arc<crate::caps::ProvisionedCaps>,
    ) -> anyhow::Result<Self> {
        use anyhow::Context;

        let gadget_id = manifest.gadget.id.as_str().to_string();
        let console = log_ctx.console.for_gadget(&gadget_id);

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

        let cached =
            CachedComponent::new(runtime, log_ctx, Arc::clone(&source), gadget_data.clone());

        let app_icon_resolver = caps
            .icon_cache
            .as_ref()
            .map(|cache| crate::icons::AppIconResolver::new(Arc::clone(cache)));

        let ui_repairs = Arc::new(Mutex::default());
        let slot = Arc::new(InstanceSlot {
            gadget_id: gadget_id.clone(),
            session_ids: Arc::new(AtomicU64::new(0)),
            view_icons: caps
                .icon_cache
                .as_ref()
                .map(|cache| crate::icons::AppIconResolver::new(Arc::clone(cache))),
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
        let handle = crate::runtime::spawn(async move {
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
    pub fn host_notes(&self) -> Option<&crate::gadget_status::HostNotes> {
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
        stamp: Option<crate::gadgets::UserStamp>,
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
        cap: &crate::caps::SqlStorageCap,
    ) -> anyhow::Result<crate::storage::GuestDatabase> {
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

    fn settings_page(&self) -> Option<crate::settings::page::SettingsPage> {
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
                    .ui_close(session, crate::wasm::runtime::limits::CallClass::Teardown)
                    .is_err()
                {
                    break;
                }
            }
            crate::best_effort::discard(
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
                crate::best_effort::discard(done.send(()), "the disable gave up waiting");
            });
            crate::best_effort::discard(
                finished.recv_timeout(self.teardown_times.abort_wait),
                "a stuck call keeps the capabilities until it ends",
            );
        }

        self.slot.release_component();
    }

    fn stats(&self, item: &str) -> anyhow::Result<Vec<crate::gadgets::StatLine>> {
        let (Some(instance), Some(lane)) = (self.current_instance(), self.slot.lane()) else {
            self.log_dispatched_while_disabled("stats()");
            anyhow::bail!("stats() called on disabled gadget");
        };
        let tree = lane
            .run_stats(item, instance.answer_wait())
            .map_err(|error| self.lane_failure("stats", error))?;
        let (rows, repaired) = crate::wasm::ui_tree::convert_stats(tree.into())
            .map_err(|message| anyhow::anyhow!("{message}"))?;
        if let Some(repaired) = repaired {
            crate::record!(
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
    fn settings_action(&self, item: &str) -> anyhow::Result<crate::gadgets::SettingsActionReply> {
        let update = self.run_alone(
            "settings_action",
            Event::SettingsAction(item.to_owned()),
            None,
        )?;
        let judged = judge_settings_action(outcome_of(update.effects, &self.console).effects);
        for (name, count) in &judged.dropped {
            crate::record!(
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
        Ok(crate::gadgets::SettingsActionReply { message })
    }

    fn set_crash_hook(&self, hook: crate::gadgets::CrashHook) {
        crate::best_effort::discard(
            self.slot.crash_hook.set(hook),
            "the host installs one hook per gadget; a second install is ignored",
        );
    }

    /// Keeps the handle for the bridge's own host code and hands it to
    /// the gadget's SQL storage, which notes a worker that outlives a call.
    fn set_host_notes(&self, notes: crate::gadget_status::HostNotes) {
        if let Some(storage) = &self.slot.caps.sql_storage {
            storage.set_host_notes(notes.clone());
        }
        // The slot first: an instance built from now on takes the handle
        // from there, and one built before is handed it below, so none is
        // missed in between.
        crate::best_effort::discard(
            self.slot.host_notes.set(notes),
            "the host hands one handle per gadget; a second one is ignored",
        );
        if let Some(instance) = self.current_instance()
            && let Some(notes) = self.slot.host_notes.get()
        {
            instance.set_host_notes(notes.clone());
        }
    }

    fn set_effect_sink(&self, sink: Arc<dyn crate::gadgets::GadgetEffectSink>) {
        crate::best_effort::discard(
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
        stamp: Option<crate::gadgets::UserStamp>,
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
            .map(|r| r as &dyn super::bindings::ResolveAppIcon);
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
        stamp: Option<crate::gadgets::UserStamp>,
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
                        .map(|r| r as &dyn super::bindings::ResolveAppIcon),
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
mod tests {
    //! Bridge-level tests.
    //!
    //! These exercise the `ensure_instance`/`take_instance`
    //! lifecycle and the constructor's fail-fast behavior
    //! directly. The full `Gadget::enable` path is not
    //! covered because `GadgetContext.settings` needs a
    //! real settings store; the primitives it composes are
    //! driven directly instead.

    use super::*;
    use crate::wasm::logging::channel::LogContext;
    use crate::wasm::runtime::WasmRuntime;
    use crate::wasm::runtime::lane::{Event, Queued};
    use crate::wasm::runtime::requests::Stamp;
    use crate::wasm::source::DirectorySource;
    use torchsnap_gadget_ui::Effect;

    pub(super) const FIXTURE_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn test_runtime() -> Arc<WasmRuntime> {
        WasmRuntime::new().expect("runtime construction succeeds")
    }

    pub(super) fn test_caps() -> Arc<crate::caps::ProvisionedCaps> {
        Arc::new(test_caps_inner())
    }

    /// Build a bridge from a committed fixture directory.
    /// Uses a fresh tempdir for `app_data_dir` so SQL
    /// storage can open without clobbering real files.
    fn test_bridge(
        fixture: &str,
        app_data_dir: &std::path::Path,
    ) -> anyhow::Result<WasmGadgetBridge> {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            DirectorySource::open(&fixture_path)
                .with_context(|| format!("open fixture `{fixture}`"))?,
        );
        let manifest = source.manifest().clone();
        WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data_dir,
            test_caps(),
        )
    }

    /// Build a bridge from a committed fixture directory with
    /// explicit caps, for tests that vary provisioned
    /// capabilities (e.g. icon-cache gating) rather than using
    /// the default `test_caps()`.
    fn test_bridge_with_caps(
        fixture: &str,
        app_data_dir: &std::path::Path,
        caps: Arc<crate::caps::ProvisionedCaps>,
    ) -> anyhow::Result<WasmGadgetBridge> {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            DirectorySource::open(&fixture_path)
                .with_context(|| format!("open fixture `{fixture}`"))?,
        );
        let manifest = source.manifest().clone();
        WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data_dir,
            caps,
        )
    }

    /// Build caps for a bridge for tests that verify SQL storage across
    /// enable cycles. Reads SQL storage from the bridge's provisioned caps.
    fn build_test_caps(bridge: &WasmGadgetBridge) -> Arc<crate::caps::ProvisionedCaps> {
        test_caps_with_sql(bridge.slot.caps.sql_storage.clone())
    }

    fn test_caps_with_sql(
        sql_storage: Option<Arc<crate::caps::SqlStorageCap>>,
    ) -> Arc<crate::caps::ProvisionedCaps> {
        Arc::new(crate::caps::ProvisionedCaps {
            sql_storage,
            ..test_caps_inner()
        })
    }

    pub(super) fn test_caps_inner() -> crate::caps::ProvisionedCaps {
        crate::caps::ProvisionedCaps {
            opener: Some(Arc::new(crate::caps::OpenerCap::from_closures(
                crate::caps::OpenerPermissions {
                    schemes: vec![],
                    open_path: false,
                    reveal_path: false,
                },
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
                Box::new(|_, _| Ok(())),
            ))),
            http: Some(Arc::new(crate::caps::HttpCap::new(vec![]))),
            filesystem: None,
            command: Some(Arc::new(crate::caps::CommandCap::from_compiled_rules(
                Vec::new(),
                std::env::temp_dir(),
            ))),
            clipboard: Some(Arc::new(crate::caps::ClipboardCap::new(Box::new(|_| {
                Ok(())
            })))),
            sql_storage: None,
            website_metadata: None,
            icon_cache: None,
            settings: None,
            frecency: None,
            path_resolver: None,
        }
    }

    #[test]
    fn new_compiles_but_does_not_instantiate() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
        assert!(!bridge.instance_is_some());
        assert!(matches!(bridge.sql_config_for_tests(), SqlConfig::None));
    }

    #[test]
    fn settings_page_comes_from_the_manifest() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let without_page = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
        assert_eq!(Gadget::settings_page(&without_page), None);

        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
        let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
            .expect("fixture manifest is readable");
        let manifest = crate::wasm::manifest::Manifest::parse(&format!(
            "{fixture_manifest}\n[settings]\nflag = true\n\
             [[settings-page.section]]\n[[settings-page.section.item]]\n\
             type = \"toggle\"\nkey = \"flag\"\nlabel = \"Flag\"\n"
        ))
        .expect("manifest with a page parses");
        assert!(manifest.settings_page.is_some());

        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let bridge = WasmGadgetBridge::new(
            manifest.clone(),
            test_runtime(),
            LogContext::test_context(),
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge construction");
        assert_eq!(Gadget::settings_page(&bridge), manifest.settings_page);
    }

    /// A bridge over the minimal fixture's component whose manifest has
    /// `extra_toml` appended, for manifest sections the fixture itself
    /// does not declare.
    fn bridge_with_manifest_extra(
        extra_toml: &str,
        app_data_dir: &std::path::Path,
    ) -> WasmGadgetBridge {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
        let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
            .expect("fixture manifest is readable");
        let manifest =
            crate::wasm::manifest::Manifest::parse(&format!("{fixture_manifest}\n{extra_toml}"))
                .expect("extended manifest parses");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data_dir,
            test_caps(),
        )
        .expect("bridge construction")
    }

    /// A bridge over the minimal fixture's component whose manifest
    /// declares `api`, and the collector that holds its records.
    fn bridge_declaring_api(
        api: &str,
        app_data_dir: &std::path::Path,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
        let fixture_manifest = std::fs::read_to_string(fixture_path.join("manifest.toml"))
            .expect("fixture manifest is readable");
        let manifest = crate::wasm::manifest::Manifest::parse(&fixture_manifest.replacen(
            "[gadget]\n",
            &format!("[gadget]\napi = \"{api}\"\n"),
            1,
        ))
        .expect("manifest with an api parses");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            app_data_dir,
            test_caps(),
        )
        .expect("bridge construction");
        (bridge, collector)
    }

    /// The versioned name of an interface of the gadget package, as the
    /// host's exports and error texts spell it.
    fn wit_name(interface: &str) -> String {
        format!(
            "torchsnap:gadget/{interface}@{}.0",
            api::GADGET_PACKAGE_API.track()
        )
    }

    /// The messages of the records of `collector` at warn level.
    fn warnings(collector: &crate::console::Collector) -> Vec<String> {
        collector
            .records()
            .iter()
            .filter(|record| record.level == Level::Warn)
            .map(|record| record.message.clone())
            .collect()
    }

    #[test]
    fn enabling_a_gadget_built_for_an_older_api_tells_the_user_to_update_the_gadget() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = bridge_declaring_api("0.2", tmp.path());

        let error = Gadget::enable(&bridge).expect_err("0.2 is not the host's API");

        assert_eq!(
            format!("{error:#}"),
            "Minimal Test Gadget was made for an older version of Torchsnap. Install an updated version of the gadget."
        );
        assert!(
            bridge.current_instance().is_none(),
            "the component is not instantiated"
        );
        assert_eq!(
            warnings(&collector),
            [format!(
                "built for gadget API 0.2, this Torchsnap needs {}, rebuild the gadget against the current SDK",
                api::GADGET_PACKAGE_API.track()
            )],
            "developers find the versions in the log"
        );
    }

    #[test]
    fn enabling_a_gadget_built_for_a_newer_api_tells_the_user_to_update_torchsnap() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) =
            bridge_declaring_api(&api::GADGET_PACKAGE_API.newer_track(), tmp.path());

        let error = Gadget::enable(&bridge).expect_err("the next minor is not the host's API");

        assert_eq!(
            format!("{error:#}"),
            "Minimal Test Gadget needs a newer version of Torchsnap. Update Torchsnap."
        );
        assert_eq!(
            warnings(&collector),
            [format!(
                "built for gadget API {}, this Torchsnap supports up to {}, update Torchsnap",
                api::GADGET_PACKAGE_API.newer_track(),
                api::GADGET_PACKAGE_API.track()
            )]
        );
    }

    #[test]
    fn a_gadget_built_for_the_hosts_api_enables() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) =
            bridge_declaring_api(&api::GADGET_PACKAGE_API.track(), tmp.path());

        Gadget::enable(&bridge).expect("the API matches");

        assert!(bridge.current_instance().is_some());
        assert_eq!(warnings(&collector), Vec::<String>::new());
    }

    #[test]
    fn a_component_for_an_older_api_without_an_api_field_gets_the_same_message() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("old-api-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            source.manifest().clone(),
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge construction");

        let error = Gadget::enable(&bridge).expect_err("the linker lacks the 0.1.0 import");

        assert_eq!(
            format!("{error:#}"),
            "Old API Test Gadget was made for an older version of Torchsnap. Install an updated version of the gadget."
        );
        assert_eq!(
            warnings(&collector),
            [format!(
                "built for gadget API 0.1, this Torchsnap needs {}, rebuild the gadget against the current SDK",
                api::GADGET_PACKAGE_API.track()
            )]
        );
    }

    #[test]
    fn the_gates_typed_mismatch_reaches_the_bridge_as_one() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("old-api-gadget", tmp.path()).expect("bridge construction");

        let error = bridge
            .ensure_instance()
            .map(|_| ())
            .expect_err("the gate refuses the 0.1.0 imports");

        // The linker's own message also names the import, so the text
        // alone would not show that the gate's typed error got through.
        assert!(
            error.downcast_ref::<api::ApiMismatch>().is_some(),
            "{error:#}"
        );
    }

    /// The fixture imports nothing and exports the interfaces of an older
    /// minor, so the export check refuses it, not the import gate.
    #[test]
    fn a_gadget_built_for_an_older_minor_is_refused_with_the_rebuild_wording() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("previous-api-gadget", tmp.path());

        let instance_error = bridge
            .ensure_instance()
            .map(|_| ())
            .expect_err("its exports are of another minor");
        assert!(
            instance_error.downcast_ref::<api::ApiMismatch>().is_some(),
            "{instance_error:#}"
        );

        let error = Gadget::enable(&bridge).expect_err("its exports are of another minor");
        assert_eq!(
            format!("{error:#}"),
            "Previous API Test Gadget was made for an older version of Torchsnap. Install an updated version of the gadget."
        );
        assert!(
            warnings(&collector)
                .iter()
                .any(|warning| warning.contains("rebuild the gadget")
                    && warning.contains(&format!("needs {}", api::GADGET_PACKAGE_API.track()))),
            "{:?}",
            warnings(&collector)
        );
    }

    /// The fixture imports `torchsnap:host/requests` of a track the host
    /// does not know yet, with a call that does not exist. The host reads
    /// the version of the import and tells the user to update Torchsnap
    /// where the gadget has no bug.
    #[test]
    fn a_gadget_that_imports_a_newer_api_needs_a_newer_torchsnap() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("newer-api-gadget", tmp.path());

        let instance_error = bridge
            .ensure_instance()
            .map(|_| ())
            .expect_err("the host has no such import");
        let mismatch = instance_error
            .downcast_ref::<api::ApiMismatch>()
            .unwrap_or_else(|| panic!("a typed mismatch, got {instance_error:#}"));
        assert_eq!(
            mismatch.user_message("Newer API Test Gadget"),
            "Newer API Test Gadget needs a newer version of Torchsnap. Update Torchsnap."
        );

        let error = Gadget::enable(&bridge).expect_err("the host has no such import");
        assert_eq!(
            format!("{error:#}"),
            "Newer API Test Gadget needs a newer version of Torchsnap. Update Torchsnap."
        );
        assert!(
            warnings(&collector).iter().any(|warning| {
                warning.contains("imports torchsnap:host")
                    && warning.contains("0.999")
                    && warning.ends_with("update Torchsnap")
            }),
            "{:?}",
            warnings(&collector)
        );
    }

    // ---- optional exports --------------------------------

    /// An enabled bridge over the fixture `fixture`.
    fn enabled_bridge(fixture: &str, dir: &std::path::Path) -> WasmGadgetBridge {
        let bridge = test_bridge(fixture, dir).expect("bridge construction");
        Gadget::enable(&bridge).expect("the fixture enables");
        bridge
    }

    /// Collects what the host would send to the launcher.
    /// A gadget id, the stamp value and the effects one `apply` carried.
    type Applied = (String, Option<crate::gadgets::UserStamp>, Vec<Effect>);

    struct RecordingSink(Mutex<std::sync::mpsc::Sender<Applied>>);

    impl crate::gadgets::GadgetEffectSink for RecordingSink {
        fn apply(
            &self,
            gadget_id: &str,
            stamp: Option<crate::gadgets::UserStamp>,
            effects: Vec<Effect>,
        ) {
            self.0
                .lock()
                .expect("the sink lock is never poisoned")
                .send((gadget_id.to_owned(), stamp, effects))
                .expect("the test listens");
        }
    }

    fn async_bridge(
        dir: &std::path::Path,
    ) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
        async_bridge_in(dir, LogContext::test_context())
    }

    fn async_bridge_in(
        dir: &std::path::Path,
        context: LogContext,
    ) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
        let (bridge, receiver) = async_bridge_edited(dir, context, |_| {});
        // The fixture's boot task asks for a refresh with the first update;
        // a test looks at what comes after it.
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the first update hands over the refresh of the boot task");
        (bridge, receiver)
    }

    /// An action event for a direct call into an instance.
    fn act(command: &str) -> Queued {
        Queued {
            event: Event::Action(command.to_owned()),
            stamp: None,
        }
    }

    fn sleep_refresh(stamp: Option<Stamp>) -> Queued {
        Queued {
            event: Event::Action(serde_json::json!({ "Do": "sleep-refresh" }).to_string()),
            stamp,
        }
    }

    #[test]
    fn a_finished_request_reaches_the_gadget_and_its_refresh_reaches_the_sink() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());

        bridge
            .lane()
            .expect("an enabled gadget has a lane")
            .enqueue(sleep_refresh(None));

        let (gadget, stamp, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh of the finished task arrives");
        assert_eq!(gadget, "async-gadget");
        assert_eq!(stamp, None);
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }

    /// The rows of the fixture's log once its lane has run everything queued.
    fn log_after_idle(bridge: &WasmGadgetBridge) -> Vec<String> {
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(
            lane.wait_idle(std::time::Duration::from_secs(10)),
            "the lane runs what was queued"
        );
        let tree = lane
            .run_stats("log", std::time::Duration::from_secs(10))
            .expect("the log answers");
        crate::wasm::ui_tree::convert_stats(tree.into())
            .expect("the log is a facts tree")
            .0
            .into_iter()
            .map(|row| row.value)
            .collect()
    }

    #[test]
    fn a_stats_item_answers_the_rows_of_the_gadget() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        let rows = Gadget::stats(&bridge, "log").expect("the log answers");

        assert_eq!(
            rows,
            vec![crate::gadgets::StatLine {
                label: "0".to_owned(),
                value: "setting theme=\"dark\"".to_owned()
            }]
        );
    }

    #[test]
    fn a_stats_item_the_gadget_does_not_know_is_an_error_with_its_text() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());

        let error = Gadget::stats(&bridge, "nope").expect_err("the item is unknown");

        assert!(
            format!("{error:#}").contains("gadget stats() returned error"),
            "{error:#}"
        );
    }

    #[test]
    fn stats_of_a_gadget_that_is_off_is_an_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("async-gadget", tmp.path()).expect("bridge");

        let error = Gadget::stats(&bridge, "log").expect_err("nothing runs");

        assert!(
            format!("{error:#}").contains("disabled gadget"),
            "{error:#}"
        );
    }

    #[test]
    fn a_settings_action_that_shows_a_message_reports_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());

        let reply = Gadget::settings_action(&bridge, "fails").expect("the action runs");

        assert_eq!(reply.message.as_deref(), Some("the action failed"));
    }

    #[test]
    fn a_settings_action_without_a_message_reports_nothing_and_alone_in_its_call() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());

        let reply = Gadget::settings_action(&bridge, "quiet").expect("the action runs");

        assert_eq!(reply.message, None);
        assert_eq!(log_after_idle(&bridge), vec!["settings action quiet"]);
    }

    #[test]
    fn a_setting_change_reaches_the_gadget_as_an_event_of_its_lane() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());

        Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));

        assert_eq!(log_after_idle(&bridge), vec!["setting theme=\"dark\""]);
    }

    fn list(prefixes: &[&str]) -> Vec<String> {
        prefixes.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn described_prefixes_are_checked_for_shape() {
        for bad in [
            &["abc"][..],
            &["=", "="][..],
            &[" "][..],
            &["toolongprefix="][..],
        ] {
            assert!(
                check_described_prefixes(&list(bad), None).is_err(),
                "{bad:?} is refused"
            );
        }
        check_described_prefixes(&list(&["=", "gh:"]), None).expect("good prefixes pass");
        check_described_prefixes(&[], None).expect("none is fine");
    }

    #[test]
    fn a_described_prefix_under_a_bundled_one_is_refused_for_a_gadget_that_does_not_ship() {
        let context = PrefixContext::Other(list(&[":"]).into());

        let problem = check_described_prefixes(&list(&[":s"]), Some(&context))
            .expect_err("`:s` starts with the bundled `:`");

        assert!(problem.to_string().contains(":s"), "{problem}");
        check_described_prefixes(&list(&[":"]), Some(&context)).expect("an equal prefix ties");
        check_described_prefixes(&list(&[":s"]), Some(&PrefixContext::Bundled))
            .expect("a bundled gadget is the reference");
    }

    /// The bridge over the async fixture, enabled, with `edit` applied to
    /// its manifest first, and the sink's receiver. Nothing of what the
    /// gadget did while it started is taken from the receiver.
    fn async_bridge_edited(
        dir: &std::path::Path,
        context: LogContext,
        edit: impl FnOnce(&mut crate::wasm::manifest::Manifest),
    ) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
        let notifier = crate::settings::notifier::SettingsNotifier::new();
        let service = crate::network::website_metadata::WebsiteMetadataService::new(
            dir.join("metadata"),
            &notifier,
            30,
        )
        .expect("construct the metadata service");
        let caps = Arc::new(crate::caps::ProvisionedCaps {
            website_metadata: Some(Arc::new(crate::caps::WebsiteMetadataCap::new(Arc::new(
                service,
            )))),
            http: Some(Arc::new(crate::caps::HttpCap::open_to_private_addresses(
                vec!["*".into()],
            ))),
            ..test_caps_inner()
        });
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join("async-gadget"))
                .expect("open the fixture"),
        );
        let mut manifest = source.manifest().clone();
        edit(&mut manifest);
        let bridge = WasmGadgetBridge::new(manifest, test_runtime(), context, source, dir, caps)
            .expect("bridge construction");
        let (sender, receiver) = std::sync::mpsc::channel();
        Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));
        Gadget::enable(&bridge).expect("the fixture enables");
        (bridge, receiver)
    }

    /// The requests fixture `fixture`, enabled, with an http cap open to
    /// every origin and a sink that records what the gadget's background
    /// calls ask the host to do.
    fn requests_bridge(
        fixture: &str,
        dir: &std::path::Path,
        context: LogContext,
    ) -> (WasmGadgetBridge, std::sync::mpsc::Receiver<Applied>) {
        let caps = Arc::new(crate::caps::ProvisionedCaps {
            http: Some(Arc::new(crate::caps::HttpCap::open_to_private_addresses(
                vec!["*".into()],
            ))),
            ..test_caps_inner()
        });
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join(fixture))
                .expect("open the fixture"),
        );
        let manifest = source.manifest().clone();
        let bridge = WasmGadgetBridge::new(manifest, test_runtime(), context, source, dir, caps)
            .expect("bridge construction");
        let (sender, receiver) = std::sync::mpsc::channel();
        Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));
        Gadget::enable(&bridge).expect("the fixture enables");
        (bridge, receiver)
    }

    #[test]
    fn a_stamped_shortcut_lends_its_stamp_to_the_request_it_starts() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = requests_bridge(
            "sdk-requests-gadget",
            tmp.path(),
            LogContext::test_context(),
        );
        let stamp = crate::gadgets::UserStamp {
            value: 9,
            user_event_at: std::time::Instant::now(),
        };

        Gadget::handle_shortcut_stamped(&bridge, "ping", Some(stamp)).expect("the shortcut runs");

        let (gadget, applied, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the dismiss of the finished request arrives");
        assert_eq!(gadget, "sdk-requests-gadget");
        assert_eq!(applied, Some(stamp));
        assert_eq!(effects, vec![Effect::Dismiss]);
    }

    /// The warnings the console holds about effects.
    fn effect_warnings(collector: &crate::console::Collector) -> Vec<String> {
        collector
            .records()
            .iter()
            .filter(|record| record.level == Level::Warn && record.target == "gadget.effect")
            .map(|record| record.message.clone())
            .collect()
    }

    #[test]
    fn a_settings_action_that_reports_a_problem_hands_it_to_the_host() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) =
            requests_bridge("requests-gadget", tmp.path(), LogContext::test_context());

        let reply = Gadget::settings_action(&bridge, "problem").expect("the action runs");

        assert_eq!(reply.message, None, "a problem is no failure of the action");
        let (gadget, applied, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the problem reaches the host");
        assert_eq!(gadget, "requests-gadget");
        assert_eq!(applied, None);
        assert_eq!(effects, vec![Effect::ReportProblem("it broke".to_owned())]);
    }

    #[test]
    fn a_settings_action_that_clears_a_problem_hands_it_to_the_host() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) =
            requests_bridge("requests-gadget", tmp.path(), LogContext::test_context());

        let reply = Gadget::settings_action(&bridge, "clear-problem").expect("the action runs");

        assert_eq!(reply.message, None);
        let (gadget, applied, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the clearing reaches the host");
        assert_eq!(gadget, "requests-gadget");
        assert_eq!(applied, None);
        assert_eq!(effects, vec![Effect::ClearProblem]);
    }

    #[test]
    fn a_settings_action_that_asks_to_search_again_hands_it_to_the_host() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) =
            requests_bridge("requests-gadget", tmp.path(), LogContext::test_context());

        Gadget::settings_action(&bridge, "refresh").expect("the action runs");

        let (_, applied, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh reaches the host");
        assert_eq!(applied, None);
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }

    #[test]
    fn a_settings_action_drops_an_effect_it_has_no_use_for_and_warns_once_by_kind() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (context, collector) = LogContext::test_context_collecting();
        let (bridge, receiver) = requests_bridge("requests-gadget", tmp.path(), context);

        let reply = Gadget::settings_action(&bridge, "dismiss").expect("the action runs");

        assert_eq!(reply.message, None);
        assert!(receiver.try_recv().is_err(), "a dismiss reaches nobody");
        let warned = effect_warnings(&collector);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("dismiss"), "{warned:?}");
    }

    #[test]
    fn a_second_message_of_a_settings_action_is_dropped_with_a_warning() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (context, collector) = LogContext::test_context_collecting();
        let (bridge, _receiver) = requests_bridge("requests-gadget", tmp.path(), context);

        let reply = Gadget::settings_action(&bridge, "two-messages").expect("the action runs");

        assert_eq!(reply.message.as_deref(), Some("first failure"));
        let warned = effect_warnings(&collector);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("show-message"), "{warned:?}");
    }

    #[test]
    fn a_blank_message_of_a_settings_action_is_still_a_failure() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("requests-gadget", tmp.path());

        let reply = Gadget::settings_action(&bridge, "blank").expect("the action runs");

        assert_eq!(reply.message.as_deref(), Some("The settings action failed"));
    }

    #[test]
    fn stats_wait_behind_the_setting_change_queued_before_them() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        let bridge = Arc::new(bridge);
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        // The lane starts nothing while the change and the stats call are
        // queued, so a stats call that skips the queue answers before the
        // change.
        lane.hold();
        Gadget::setting_changed(&*bridge, "volume", serde_json::json!(7));

        let asking = Arc::clone(&bridge);
        let stats = std::thread::spawn(move || Gadget::stats(&*asking, "log"));
        lane.wait_pending(2);
        lane.open();

        let rows = stats
            .join()
            .expect("the stats thread ends")
            .expect("the fixture answers stats");
        let logged: Vec<&str> = rows.iter().map(|row| row.value.as_str()).collect();
        assert_eq!(logged, ["setting volume=7"]);
    }

    #[test]
    fn the_effects_held_from_start_arrive_with_the_first_update() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (_bridge, receiver) =
            async_bridge_edited(tmp.path(), LogContext::test_context(), |_| {});

        let (gadget, stamp, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the refresh of the boot task arrives with the first update");

        assert_eq!(gadget, "async-gadget");
        assert_eq!(stamp, None);
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }

    #[test]
    fn a_stamped_action_lends_its_stamp_to_the_request_it_starts() {
        let server = httpmock::MockServer::start();
        let _page = server.mock(|when, then| {
            when.method(httpmock::Method::GET);
            then.status(200);
        });
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());
        let stamp = crate::gadgets::UserStamp {
            value: 7,
            user_event_at: std::time::Instant::now(),
        };
        let command =
            serde_json::json!({ "Do": format!("http-dismiss:{}", server.url("/")) }).to_string();

        crate::gadgets::ErasedSearch::execute_stamped(&bridge, &command, Some(stamp))
            .expect("the action runs");

        let (gadget, applied, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the dismiss of the finished request arrives");
        assert_eq!(gadget, "async-gadget");
        assert_eq!(applied, Some(stamp));
        assert_eq!(effects, vec![Effect::Dismiss]);
    }

    /// What is left of a gadget whose enable failed after its guest started.
    fn assert_start_undone(bridge: &WasmGadgetBridge) {
        assert!(!bridge.instance_is_some(), "the instance is gone");
        assert!(bridge.lane().is_none(), "the lane is gone");
    }

    /// [`test_bridge`] with a console the test reads.
    fn test_bridge_collecting(
        fixture: &str,
        app_data_dir: &std::path::Path,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let source: Arc<dyn GadgetSource + Send + Sync> = Arc::new(
            DirectorySource::open(std::path::Path::new(FIXTURE_ROOT).join(fixture))
                .expect("open the fixture"),
        );
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            app_data_dir,
            test_caps(),
        )
        .expect("bridge construction");
        (bridge, collector)
    }

    /// How often the host called the guest's `disable`, whether it ran or
    /// failed: either way the call writes a record about it.
    fn guest_disables(collector: &crate::console::Collector) -> usize {
        collector
            .records()
            .iter()
            .filter(|record| record.message.contains("isabled"))
            .count()
    }

    #[test]
    fn a_describe_that_traps_fails_the_enable_and_undoes_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("describe-trap-gadget", tmp.path());

        let error = Gadget::enable(&bridge).expect_err("the describe traps");
        assert_eq!(
            guest_disables(&collector),
            0,
            "a trap poisons the store, so the guest's disable cannot run"
        );

        assert!(
            format!("{error:#}").contains("ask the gadget to describe itself"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
    }

    #[test]
    fn a_first_update_that_fails_fails_the_enable_and_undoes_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("first-update-fails-gadget", tmp.path());

        let error = Gadget::enable(&bridge).expect_err("the first update answers an error");
        assert_eq!(
            guest_disables(&collector),
            1,
            "the store is healthy, so the guest gets to stop what it started"
        );

        assert!(
            format!("{error:#}").contains("the gadget's first update failed"),
            "{error:#}"
        );
        assert!(
            format!("{error:#}").contains("update() intentionally fails"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
    }

    #[test]
    fn a_start_that_fails_after_the_guest_began_a_request_cancels_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("bad-prefix-gadget", tmp.path()).expect("bridge");

        let error = Gadget::enable(&bridge).expect_err("the prefix is refused");

        assert!(
            format!("{error:#}").contains("check the prefixes the gadget describes"),
            "{error:#}"
        );
        assert_eq!(
            bridge.slot.request_ids.load(Ordering::SeqCst),
            1,
            "the guest's start began a request"
        );
        let tables = bridge.slot.built_tables.lock().expect("not poisoned");
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].open_requests(), 0, "the sleep is cancelled");
        assert_start_undone(&bridge);
    }

    // A call may start a request only in the exports made for the gadget's
    // own work. The fixture tries from `describe` and from `stats` and
    // records what the host answered.

    const REFUSED_START: &str = "not-in-call";

    #[test]
    fn a_stats_call_may_not_start_a_request() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("requests-gadget", tmp.path());

        let rows = Gadget::stats(&bridge, "start").expect("the fixture answers stats");

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value, REFUSED_START);
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert_eq!(lane.target().open_requests(), 0, "nothing was started");
    }

    #[test]
    fn a_describe_call_may_not_start_a_request() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("requests-gadget", tmp.path());

        let rows = Gadget::stats(&bridge, "log").expect("the fixture answers stats");

        let described: Vec<&str> = rows.iter().map(|row| row.value.as_str()).collect();
        assert_eq!(described, [format!("describe: {REFUSED_START}")]);
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert_eq!(lane.target().open_requests(), 0, "nothing was started");
    }

    #[test]
    fn a_search_may_start_a_request() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("requests-gadget", tmp.path());

        ErasedSearch::search(&bridge, "go", None);

        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert_eq!(lane.target().open_requests(), 1);
    }

    #[test]
    fn a_gadget_that_uses_requests_and_no_website_metadata_enables_without_that_grant() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("sdk-requests-gadget", tmp.path());

        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert_eq!(lane.target().open_requests(), 1, "its start sleeps");
    }

    #[test]
    fn a_first_update_that_asks_to_be_called_again_gets_that_call() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("first-update-wakes-gadget", tmp.path()).expect("bridge");
        let (sender, receiver) = std::sync::mpsc::channel();
        Gadget::set_effect_sink(&bridge, Arc::new(RecordingSink(Mutex::new(sender))));

        Gadget::enable(&bridge).expect("the fixture enables");

        let (_, _, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the call that the wake asked for answers its effect");
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }

    #[test]
    fn the_described_prefixes_are_the_ones_the_host_routes_by() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) =
            async_bridge_edited(tmp.path(), LogContext::test_context(), |_| {});

        assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);
    }

    #[test]
    fn a_failed_start_ends_what_the_gadget_started() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        do_mode(&bridge, "sleep-long");
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert_eq!(lane.target().open_requests(), 1, "the task's sleep runs");
        let instance = bridge.current_instance().expect("an enabled gadget lives");

        bridge.slot.fail_start(instance, false);

        assert!(lane.is_closed());
        assert_eq!(lane.target().open_requests(), 0, "the sleep is cancelled");
        assert!(bridge.lane().is_none());
        assert!(bridge.current_instance().is_none());
        assert!(Gadget::search_prefixes(&bridge).is_empty());
    }

    #[test]
    fn the_described_prefixes_stop_routing_when_the_gadget_is_turned_off() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        assert_eq!(&*Gadget::search_prefixes(&bridge), ["as:"]);

        Gadget::disable(&bridge);

        assert!(Gadget::search_prefixes(&bridge).is_empty());
    }

    // ----- views the gadget describes --------------------------------

    fn view_names(bridge: &WasmGadgetBridge) -> Vec<(String, Option<String>)> {
        Gadget::views(bridge)
            .iter()
            .map(|info| (info.name.clone(), info.prefix.clone()))
            .collect()
    }

    #[test]
    fn describe_is_read_once_after_enable_and_forgotten_on_disable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("views-gadget", tmp.path()).expect("bridge");
        assert!(view_names(&bridge).is_empty(), "nothing before the start");

        Gadget::enable(&bridge).expect("enables");

        assert_eq!(
            view_names(&bridge),
            [
                ("list".to_owned(), Some("v ".to_owned())),
                ("plain".to_owned(), None)
            ]
        );
        assert!(Gadget::views(&bridge)[0].record_frecency);
        let views = Gadget::views(&bridge);
        let titles: Vec<Option<&str>> = views.iter().map(|info| info.title.as_deref()).collect();
        assert_eq!(
            titles,
            [Some("Notes"), None],
            "the title travels from the gadget"
        );
        assert_eq!(&*Gadget::search_prefixes(&bridge), ["vs "]);

        Gadget::disable(&bridge);

        assert!(view_names(&bridge).is_empty());
        assert!(Gadget::search_prefixes(&bridge).is_empty());
    }

    #[test]
    fn a_gadget_without_views_describes_none() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        assert!(view_names(&bridge).is_empty(), "the SDK answers no views");
    }

    // ----- view sessions through the lane --------------------------

    pub(super) type Views = tokio::sync::mpsc::UnboundedReceiver<crate::views::ViewMessage>;

    /// The next message of a session, waited for on the lane's thread.
    pub(super) fn next_view_message(received: &mut Views) -> crate::views::ViewMessage {
        crate::runtime::block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), received.recv())
                .await
                .expect("a message comes")
                .expect("the lane keeps the channel open")
        })
    }

    pub(super) fn item_keys(message: &crate::views::ViewMessage) -> Vec<String> {
        let crate::views::ViewMessage::Update {
            tree: Some(tree), ..
        } = message
        else {
            panic!("an update with a tree, got {message:?}");
        };
        tree.collection()
            .expect("a list")
            .items()
            .iter()
            .filter_map(|slot| slot.item())
            .map(|item| item.key().to_owned())
            .collect()
    }

    fn open_list(bridge: &WasmGadgetBridge) -> (crate::views::SessionId, Views) {
        let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
        let id = Gadget::view_sessions(bridge)
            .expect("an enabled gadget has sessions")
            .open(
                crate::views::OpenView {
                    view: "list".into(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("opens");
        let first = next_view_message(&mut received);
        assert_eq!(item_keys(&first), ["milk", "bread"]);
        (id, received)
    }

    fn enabled_views_bridge(tmp: &std::path::Path) -> WasmGadgetBridge {
        let bridge = test_bridge("views-gadget", tmp).expect("bridge");
        Gadget::enable(&bridge).expect("enables");
        bridge
    }

    // ----- the collection window through a real guest ---------------

    fn open_letters(
        bridge: &WasmGadgetBridge,
        remembered: Option<&str>,
    ) -> (crate::views::SessionId, Views, crate::views::ViewMessage) {
        let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
        let id = Gadget::view_sessions(bridge)
            .expect("an enabled gadget has sessions")
            .open(
                crate::views::OpenView {
                    view: "letters".into(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: remembered.map(str::to_owned),
                },
                sink,
            )
            .expect("opens");
        let first = next_view_message(&mut received);
        (id, received, first)
    }

    fn offset_of(message: &crate::views::ViewMessage) -> u32 {
        let crate::views::ViewMessage::Update {
            tree: Some(tree), ..
        } = message
        else {
            panic!("an update with a tree, got {message:?}");
        };
        tree.collection().expect("a list").offset()
    }

    fn window(start: u32, count: u32) -> crate::views::CollectionWindow {
        crate::views::CollectionWindow {
            start,
            count,
            selected: None,
            visible: start..start + 8,
        }
    }

    #[test]
    fn a_window_ask_reaches_the_guest_and_its_tree_answers_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
        Gadget::enable(&bridge).expect("enables");
        let (id, mut received, first) = open_letters(&bridge, None);
        assert_eq!(offset_of(&first), 0);
        let sessions = Gadget::view_sessions(&bridge).expect("sessions");

        sessions.want_window(id, window(5_000, 60));
        let scrolled = next_view_message(&mut received);
        assert_eq!(offset_of(&scrolled), 5_000);
        assert_eq!(item_keys(&scrolled).len(), 60);

        // A call for another reason keeps the window where it is.
        sessions.send(
            id,
            crate::views::UiEvent::Selected(Some("letter 5001".into())),
            None,
        );
        let kept = next_view_message(&mut received);
        assert!(
            matches!(&kept, crate::views::ViewMessage::Update { tree: None, .. }),
            "the same window, so the same tree: {kept:?}"
        );
    }

    #[test]
    fn image_bytes_from_the_guest_are_kept_within_the_limit_for_one_image() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());
        let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
        Gadget::view_sessions(&bridge)
            .expect("an enabled gadget has sessions")
            .open(
                crate::views::OpenView {
                    view: "pictures".into(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("opens");
        let crate::views::ViewMessage::Update { tree, images, .. } =
            next_view_message(&mut received)
        else {
            panic!("the first tree");
        };
        assert!(tree.is_some());
        let small = crate::views::StoreKey::Bytes("small".into());
        assert_eq!(
            images.get(&small).map(|bytes| &**bytes),
            Some(&[1u8, 2, 3][..])
        );
        assert!(
            !images.contains_key(&crate::views::StoreKey::Bytes("large".into())),
            "one byte over 8 MiB is refused"
        );
        let refused = collector
            .records()
            .iter()
            .any(|record| record.message.contains("\"large\"") && record.message.contains("8 MiB"));
        assert!(refused, "the refusal is written to the console");
    }

    #[test]
    fn a_search_inline_from_the_guest_carries_its_package_picture_and_its_links_as_text() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = collecting_bridge("images-gadget", tmp.path());

        let Some(GadgetResponse::WithInline {
            inline: crate::commands::types::InlineAnswer::Offer(offer),
            results: None,
        }) = bridge.search("anything", None)
        else {
            panic!("the fixture offers an inline view");
        };

        let picture =
            std::fs::read(std::path::Path::new(FIXTURE_ROOT).join("images-gadget/pic.png"))
                .expect("the fixture's picture");
        assert_eq!(
            offer.images.get("pic.png").map(|bytes| &**bytes),
            Some(&picture[..]),
            "the package picture comes with the offer"
        );
        let note = offer.markdown.get("/note").expect("the note is parsed");
        let torchsnap_markdown::Block::Paragraph(runs) = &note.blocks[0] else {
            panic!("a paragraph: {note:?}");
        };
        let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
        assert_eq!(texts.concat(), "See docs for more");
        assert!(
            runs.iter().all(|run| run.link.is_none()),
            "a search's inline opens no link: {runs:?}"
        );
        // The picture's 4:3 box makes the content taller than the frame,
        // which the validator records as a repair; no file failed.
        let warned = warnings(&collector);
        assert!(
            !warned.iter().any(|warning| warning.contains("image file")),
            "{warned:?}"
        );
    }

    /// The first console record of `collector` from now on that
    /// `matches`, waited for at most ten seconds.
    fn next_record_matching(
        collector: &crate::console::Collector,
        matches: impl Fn(&crate::console::Record) -> bool,
    ) -> Option<Arc<crate::console::Record>> {
        let mut subscription = collector.subscribe().expect("collecting");
        crate::runtime::block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    let batch = subscription.next(64).await.ok()?;
                    if let Some(record) = batch.records.into_iter().find(|record| matches(record)) {
                        return Some(record);
                    }
                }
            })
            .await
            .ok()
            .flatten()
        })
    }

    #[test]
    fn markdown_links_from_the_guest_open_only_as_the_link_rule_and_the_opener_allow() {
        use crate::views::LinkRefused;
        const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

        let tmp = tempfile::tempdir().expect("tempdir");
        let host = Arc::new(crate::host::testing::RecordingHost::rooted_at(tmp.path()));
        let caps = Arc::new(crate::caps::ProvisionedCaps {
            opener: Some(Arc::new(crate::caps::OpenerCap::from_services(
                Arc::clone(&host) as Arc<dyn crate::host::HostServices>,
                crate::caps::OpenerPermissions {
                    schemes: vec!["https".into()],
                    open_path: false,
                    reveal_path: false,
                },
            ))),
            ..test_caps_inner()
        });
        let (bridge, collector) = collecting_bridge_with("images-gadget", tmp.path(), caps);
        let sessions = Gadget::view_sessions(&bridge).expect("an enabled gadget has sessions");
        let (sink, mut received) = tokio::sync::mpsc::unbounded_channel();
        let id = sessions
            .open(
                crate::views::OpenView {
                    view: "notes".into(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("opens");
        let crate::views::ViewMessage::Update {
            version, markdown, ..
        } = next_view_message(&mut received)
        else {
            panic!("the first tree");
        };

        // The parsed document keeps all three texts; the target the link
        // rule refuses is gone, and so is the one the opener does not
        // grant.
        let document = markdown.get("/md").expect("the markdown node is parsed");
        let torchsnap_markdown::Block::Paragraph(inlines) = &document.blocks[0] else {
            panic!("one paragraph");
        };
        let target_of = |text: &str| {
            inlines
                .iter()
                .find(|inline| inline.text.contains(text))
                .unwrap_or_else(|| panic!("the text {text} stays"))
                .link
                .clone()
        };
        assert_eq!(
            target_of("docs").as_deref(),
            Some("https://example.com/docs")
        );
        assert_eq!(target_of("apple"), None);
        assert_eq!(target_of("plain"), None, "the opener grants https only");

        let user = || crate::gadgets::UserStamp {
            value: 1,
            user_event_at: std::time::Instant::now(),
        };
        let opened = sessions
            .open_link(id, version, "/md#link0", user())
            .expect("the https link opens");
        assert_eq!(opened.host(), "example.com");
        assert!(host.wait_for_call("open_url https://example.com/docs", WAIT));
        assert_eq!(
            sessions.open_link(id, version, "/md#link1", user()),
            Err(LinkRefused::NoSuchLink),
            "neither refused target is a link"
        );

        *host.open_url_error.lock().expect("not poisoned") = Some("no browser".into());
        let failed = std::thread::scope(|scope| {
            let waiter = scope.spawn(|| {
                next_record_matching(&collector, |record| record.message.contains("did not open"))
            });
            sessions
                .open_link(id, version, "/md#link0", user())
                .expect("the check passes; the open fails later");
            waiter.join().expect("the waiter ends")
        })
        .expect("a failed open is written to the console");
        assert!(
            failed.message.contains("https://example.com/docs")
                && failed.message.contains("no browser"),
            "the record names the link and the host's cause: {}",
            failed.message
        );
    }

    #[test]
    fn a_view_opens_around_the_key_the_launcher_remembered() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("collection-gadget", tmp.path()).expect("bridge");
        Gadget::enable(&bridge).expect("enables");
        let (_, _, first) = open_letters(&bridge, Some("letter 7000"));
        assert!(item_keys(&first).contains(&"letter 7000".to_owned()));
        assert_eq!(offset_of(&first), 6_975);
    }

    #[test]
    fn open_then_update_then_close_reach_the_gadget_in_order() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_views_bridge(tmp.path());
        let (id, mut received) = open_list(&bridge);
        let sessions = Gadget::view_sessions(&bridge).expect("sessions");

        sessions.send(id, crate::views::UiEvent::Query("mi".into()), None);
        assert_eq!(item_keys(&next_view_message(&mut received)), ["milk"]);

        sessions.close(id);
        let lane = bridge.lane().expect("lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        // The SDK forgot the session, so a further event reaches no view.
        assert_eq!(
            sessions.send(id, crate::views::UiEvent::Query("x".into()), None),
            None
        );
    }

    #[test]
    fn a_trapping_view_call_crashes_the_gadget_and_ends_the_session_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_views_bridge(tmp.path());
        let (id, mut received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");

        Gadget::view_sessions(&bridge).expect("sessions").send(
            id,
            crate::views::UiEvent::Action("\"Panic\"".into()),
            None,
        );

        let ended = next_view_message(&mut received);
        assert!(
            matches!(
                ended,
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Crashed,
                    ..
                }
            ),
            "{ended:?}"
        );
        // Whatever the drain still had to send is out once it is idle.
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        assert!(received.try_recv().is_err(), "nothing follows the end");
        assert!(bridge.lane().is_none(), "the crash took the lane");
    }

    #[test]
    fn disable_ends_every_session_once_and_pays_the_close_it_owes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let (_id, mut received) = open_list(&bridge);

        Gadget::disable(&bridge);

        let ended = next_view_message(&mut received);
        assert!(
            matches!(
                ended,
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Disabled,
                    ..
                }
            ),
            "{ended:?}"
        );
        assert!(received.try_recv().is_err(), "one end only");
        assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
    }

    #[test]
    fn quit_after_shutdown_began_still_ends_the_sessions_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_views_bridge(tmp.path());
        let (_id, mut received) = open_list(&bridge);

        Gadget::begin_shutdown(&bridge);
        Gadget::disable(&bridge);

        let ended = next_view_message(&mut received);
        assert!(
            matches!(
                ended,
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Disabled,
                    ..
                }
            ),
            "{ended:?}"
        );
        assert!(received.try_recv().is_err(), "one end only");
    }

    #[test]
    fn quit_after_shutdown_began_closes_an_open_session_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let (_id, mut received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        Gadget::begin_shutdown(&bridge);
        Gadget::disable_by(
            &bridge,
            std::time::Instant::now() + std::time::Duration::from_secs(10),
        );

        assert!(matches!(
            next_view_message(&mut received),
            crate::views::ViewMessage::Ended { .. }
        ));
        assert!(received.try_recv().is_err(), "one end only");
        assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
    }

    /// The records of the guest's `ui.close` and `disable` calls, in order.
    fn closes_and_disables(collector: &crate::console::Collector) -> Vec<&'static str> {
        collector
            .records()
            .iter()
            .filter_map(|record| {
                if record.message.contains("closed a view") {
                    Some("close")
                } else if record.message.contains("isabled") {
                    Some("disable")
                } else {
                    None
                }
            })
            .collect()
    }

    fn open_view(bridge: &WasmGadgetBridge, view: &str) -> (crate::views::SessionId, Views) {
        let (sink, received) = tokio::sync::mpsc::unbounded_channel();
        let id = Gadget::view_sessions(bridge)
            .expect("an enabled gadget has sessions")
            .open(
                crate::views::OpenView {
                    view: view.into(),
                    argument: None,
                    query: String::new(),
                    stamp: None,
                    rebuild: false,
                    remembered: None,
                },
                sink,
            )
            .expect("opens");
        (id, received)
    }

    #[test]
    fn a_crash_ends_every_session_as_crashed_without_close() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let (id, mut received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");

        Gadget::view_sessions(&bridge).expect("sessions").send(
            id,
            crate::views::UiEvent::Action("\"Panic\"".into()),
            None,
        );
        let ended = next_view_message(&mut received);
        assert!(
            matches!(
                ended,
                crate::views::ViewMessage::Ended {
                    reason: crate::views::EndReason::Crashed,
                    ..
                }
            ),
            "{ended:?}"
        );
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        assert!(received.try_recv().is_err(), "nothing follows the end");
        Gadget::disable(&bridge);

        assert!(
            !closes_and_disables(&collector).contains(&"close"),
            "a crashed store takes no close"
        );
    }

    #[test]
    fn disable_calls_close_once_per_opened_session_when_the_instance_stopped() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let (_id, _received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        Gadget::disable(&bridge);

        assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
        assert!(lane.take_owed_closes().is_empty(), "each close ran once");
    }

    #[test]
    fn disable_calls_no_close_for_a_session_whose_open_never_ran() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let lane = bridge.lane().expect("lane");
        // Held, so the open waits in its queue when the disable comes.
        lane.hold();
        let (_id, mut received) = open_view(&bridge, "list");

        Gadget::disable(&bridge);

        assert!(matches!(
            next_view_message(&mut received),
            crate::views::ViewMessage::Ended { .. }
        ));
        assert_eq!(closes_and_disables(&collector), ["disable"]);
    }

    /// A bridge whose disable cuts a running call after 200 ms.
    fn cutting_views_bridge(
        tmp: &std::path::Path,
    ) -> (Arc<WasmGadgetBridge>, crate::console::Collector) {
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp);
        let bridge = bridge.with_teardown_times(
            std::time::Duration::from_millis(200),
            std::time::Duration::from_secs(1),
        );
        Gadget::enable(&bridge).expect("enables");
        (Arc::new(bridge), collector)
    }

    /// Open the list and send it the looping message; returns once the
    /// lane runs the loop.
    fn spin_the_list(bridge: &WasmGadgetBridge) -> Views {
        let (id, received) = open_list(bridge);
        let lane = bridge.lane().expect("lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        Gadget::view_sessions(bridge).expect("sessions").send(
            id,
            crate::views::UiEvent::Action("\"Spin\"".into()),
            None,
        );
        let instance = bridge.current_instance().expect("an instance");
        let since = std::time::Instant::now();
        while instance.running_for().is_none() {
            assert!(
                since.elapsed() < std::time::Duration::from_secs(10),
                "the loop never started"
            );
            std::thread::yield_now();
        }
        received
    }

    /// The views fixture on a runtime under `limits`, enabled.
    fn views_bridge_under(
        tmp: &std::path::Path,
        limits: crate::wasm::runtime::limits::GuestLimits,
    ) -> Arc<WasmGadgetBridge> {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("views-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let bridge = WasmGadgetBridge::new(
            manifest,
            WasmRuntime::with_limits(limits).expect("runtime"),
            LogContext::test_context(),
            source,
            tmp,
            test_caps(),
        )
        .expect("bridge");
        Gadget::enable(&bridge).expect("enables");
        Arc::new(bridge)
    }

    /// The closes a turn-off owes the open views run as teardown calls: a
    /// view whose `close` loops holds the turn-off for the short teardown
    /// limit, not for a view call's limit.
    #[test]
    fn a_view_close_that_loops_at_a_turn_off_is_cut_at_the_teardown_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = views_bridge_under(
            tmp.path(),
            crate::wasm::runtime::limits::GuestLimits {
                quick: std::time::Duration::from_secs(5),
                teardown: std::time::Duration::from_millis(200),
                tick: std::time::Duration::from_millis(5),
                ..Default::default()
            },
        );
        let (id, _received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");
        Gadget::view_sessions(&*bridge).expect("sessions").send(
            id,
            crate::views::UiEvent::Action("\"StickOnClose\"".into()),
            None,
        );
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        let disabling = std::time::Instant::now();
        let turning_off = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || turning_off.disable());

        assert!(
            disabling.elapsed() < std::time::Duration::from_secs(3),
            "the close ran to the view limit: {:?}",
            disabling.elapsed()
        );
    }

    #[test]
    fn a_gadget_looping_in_a_view_update_does_not_block_disable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = cutting_views_bridge(tmp.path());
        let _received = spin_the_list(&bridge);

        let disabling = std::time::Instant::now();
        let turning_off = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || turning_off.disable());

        assert!(
            disabling.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            disabling.elapsed()
        );
        assert!(
            closes_and_disables(&collector).is_empty(),
            "the stuck path calls neither close nor disable: {:?}",
            closes_and_disables(&collector)
        );
    }

    #[test]
    fn a_gadget_looping_in_a_view_update_does_not_block_quit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = cutting_views_bridge(tmp.path());
        let _received = spin_the_list(&bridge);

        let quitting = std::time::Instant::now();
        let turning_off = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || {
            Gadget::begin_shutdown(&*turning_off);
            Gadget::disable_by(
                &*turning_off,
                std::time::Instant::now() + std::time::Duration::from_secs(2),
            );
        });

        assert!(
            quitting.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            quitting.elapsed()
        );
        assert!(closes_and_disables(&collector).is_empty());
    }

    #[test]
    fn quit_calls_close_once_per_opened_session_before_disable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("views-gadget", tmp.path());
        Gadget::enable(&bridge).expect("enables");
        let (_id, _received) = open_list(&bridge);
        assert!(
            bridge
                .lane()
                .expect("lane")
                .wait_idle(std::time::Duration::from_secs(10))
        );

        Gadget::begin_shutdown(&bridge);
        Gadget::disable_by(
            &bridge,
            std::time::Instant::now() + std::time::Duration::from_secs(2),
        );

        assert_eq!(closes_and_disables(&collector), ["close", "disable"]);
    }

    #[test]
    fn a_gadget_whose_describe_names_a_view_twice_fails_the_enable_with_the_reason() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("bad-views-gadget", tmp.path()).expect("bridge");

        let error = Gadget::enable(&bridge).expect_err("the name is used twice");

        let chain = format!("{error:#}");
        assert!(
            chain.contains("check the views the gadget describes"),
            "{chain}"
        );
        assert!(
            chain.contains("the view name `twin` is used twice"),
            "{chain}"
        );
        assert!(view_names(&bridge).is_empty());
        assert_start_undone(&bridge);
    }

    /// Runs the fixture's action `mode` and waits for its answer.
    fn do_mode(bridge: &WasmGadgetBridge, mode: &str) {
        ErasedSearch::execute(bridge, &serde_json::json!({ "Do": mode }).to_string())
            .expect("the fixture takes the mode");
    }

    #[test]
    fn a_subscribed_timer_ticks_the_gadget_on_its_lane() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());

        do_mode(&bridge, "fast-timer:50");

        let (gadget, _, effects) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a tick arrives");
        assert_eq!(gadget, "async-gadget");
        assert_eq!(effects, vec![Effect::RerunQuery]);
    }

    #[test]
    fn a_list_without_the_timer_stops_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());
        do_mode(&bridge, "fast-timer:50");
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a tick arrives");

        do_mode(&bridge, "fast-timer:0");
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        assert_no_more_ticks(&receiver);
        assert_eq!(lane.target().running_timers(), 0);
    }

    /// Takes the ticks that were already on their way, then expects
    /// silence. A timer that still ticks never lets the receiver rest, so
    /// the wait is bounded and the test fails and does not hang.
    fn assert_no_more_ticks(receiver: &std::sync::mpsc::Receiver<Applied>) {
        let give_up = std::time::Instant::now() + std::time::Duration::from_secs(1);
        while receiver
            .recv_timeout(std::time::Duration::from_millis(200))
            .is_ok()
        {
            assert!(std::time::Instant::now() < give_up, "the timer still ticks");
        }
    }

    #[test]
    fn a_gadget_that_turns_off_keeps_no_timer_running() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());
        do_mode(&bridge, "fast-timer:50");
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a tick arrives");
        let lane = bridge.lane().expect("an enabled gadget has a lane");

        Gadget::disable(&bridge);

        // The lane's own check would end a timer on its next fire as well,
        // so the set itself is asked.
        assert_eq!(lane.target().running_timers(), 0);
        assert_no_more_ticks(&receiver);
    }

    #[test]
    fn the_seventeenth_timer_of_a_gadget_is_warned_about_by_key() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (context, collector) = LogContext::test_context_collecting();
        let (bridge, _receiver) = async_bridge_in(tmp.path(), context);

        do_mode(&bridge, "timers:17");
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        let warned = warnings(&collector);
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("t16"), "{warned:?}");
    }

    #[test]
    fn a_search_that_asks_to_be_called_again_gets_a_call_without_a_user_event() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());

        assert!(
            ErasedSearch::search(&bridge, "spin", None).is_none(),
            "the gadget takes no part in the list"
        );

        assert_eq!(
            log_after_idle(&bridge),
            vec!["spun"],
            "the call the wake asked for finished the task"
        );
    }

    #[test]
    fn a_disabled_gadget_has_no_lane_and_the_old_lane_takes_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, receiver) = async_bridge(tmp.path());
        let lane = bridge.lane().expect("an enabled gadget has a lane");

        Gadget::disable(&bridge);

        assert!(bridge.lane().is_none());
        lane.enqueue(sleep_refresh(None));
        assert!(
            receiver
                .recv_timeout(std::time::Duration::from_millis(300))
                .is_err(),
            "a closed lane starts no call"
        );
    }

    #[test]
    fn a_component_that_exports_only_lifecycle_enables_and_answers_nothing_else() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

        assert!(ErasedSearch::entries(&bridge).is_empty());
        assert!(ErasedSearch::search(&bridge, "anything", None).is_none());
        // A setting change has no listener, which is no failure.
        Gadget::setting_changed(&bridge, "key", serde_json::json!(1));
        Gadget::disable(&bridge);
    }

    /// A bridge over `fixture` whose manifest `edit` changed, for a
    /// manifest that declares more than the component exports.
    fn bridge_with_manifest(
        fixture: &str,
        dir: &std::path::Path,
        edit: impl FnOnce(&mut Manifest),
    ) -> WasmGadgetBridge {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let mut manifest = source.manifest().clone();
        edit(&mut manifest);
        WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            dir,
            test_caps(),
        )
        .expect("bridge construction")
    }

    #[test]
    fn enable_refuses_a_declared_task_the_component_cannot_run() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
            manifest.schedules.insert(
                "cleanup".to_owned(),
                crate::wasm::manifest::ScheduleDef {
                    cron: "0 * * * *".to_owned(),
                },
            );
        });
        let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
        assert!(
            format!("{error:#}").contains(&wit_name("gadget-events")),
            "{error:#}"
        );
        assert!(
            !bridge.instance_is_some(),
            "a refused enable leaves no instance"
        );
    }

    #[test]
    fn enable_refuses_a_declared_shortcut_the_component_cannot_handle() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
            manifest.shortcuts.insert(
                "open".to_owned(),
                crate::wasm::manifest::ShortcutDef {
                    label: "Open".to_owned(),
                    default: "CmdOrCtrl+Shift+O".to_owned(),
                },
            );
        });
        let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
        assert!(
            format!("{error:#}").contains(&wit_name("gadget-events")),
            "{error:#}"
        );
        assert!(!bridge.instance_is_some());
    }

    /// A settings page of one section that holds `item`.
    fn page_of(item: crate::settings::page::Item) -> crate::settings::page::SettingsPage {
        crate::settings::page::SettingsPage {
            sections: vec![crate::settings::page::Section {
                title: None,
                items: vec![item],
            }],
        }
    }

    #[test]
    fn enable_refuses_settings_stats_or_actions_the_component_cannot_answer() {
        use crate::settings::page::{ActionStyle, Item};
        let stats = Item::Stats {
            label: None,
            source: "counts".to_owned(),
            refresh: false,
        };
        let action = Item::Action {
            label: "Clear".to_owned(),
            description: None,
            action: "clear".to_owned(),
            style: ActionStyle::Normal,
            button: None,
            confirm: None,
            enabled_when: Vec::new(),
        };
        for item in [stats, action] {
            let tmp = tempfile::tempdir().expect("tempdir");
            let page = page_of(item.clone());
            let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
                manifest.settings_page = Some(page);
            });
            let error = Gadget::enable(&bridge).expect_err("no gadget-events export");
            let message = format!("{error:#}");
            assert!(
                message.contains(&wit_name("gadget-events"))
                    && message.contains("settings page stats or action items"),
                "{item:?}: {message}"
            );
            assert!(!bridge.instance_is_some(), "{item:?}");
        }
    }

    #[test]
    fn enable_takes_a_settings_page_without_stats_or_actions_without_gadget_events() {
        use crate::settings::page::Item;
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest("lifecycle-only-gadget", tmp.path(), |manifest| {
            manifest.settings_page = Some(page_of(Item::Note {
                text: "Nothing to set".to_owned(),
                link: None,
            }));
        });
        Gadget::enable(&bridge).expect("a note needs no export");
        Gadget::disable(&bridge);
    }

    #[test]
    fn a_call_for_an_export_the_component_lacks_fails_naming_the_interface() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());

        let execute =
            ErasedSearch::execute(&bridge, "command").expect_err("no gadget-events export");
        assert!(
            format!("{execute:#}").contains(&format!(
                "the gadget does not export {}",
                wit_name("gadget-events")
            )),
            "{execute:#}"
        );
        let press = Gadget::handle_shortcut(&bridge, "id").expect_err("no gadget-events export");
        assert!(
            format!("{press:#}").contains(&format!(
                "the gadget does not export {}",
                wit_name("gadget-events")
            )),
            "{press:#}"
        );
    }

    /// An enabled bridge over `fixture` and the collector that holds its
    /// records.
    pub(super) fn collecting_bridge(
        fixture: &str,
        dir: &std::path::Path,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        collecting_bridge_with(fixture, dir, test_caps())
    }

    /// `collecting_bridge` with the capabilities `caps`.
    pub(super) fn collecting_bridge_with(
        fixture: &str,
        dir: &std::path::Path,
        caps: Arc<crate::caps::ProvisionedCaps>,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join(fixture);
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(manifest, test_runtime(), context, source, dir, caps)
            .expect("bridge construction");
        Gadget::enable(&bridge).expect("the fixture enables");
        (bridge, collector)
    }

    #[test]
    fn a_background_event_for_a_component_without_gadget_events_warns_by_gadget_and_event() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());

        Gadget::setting_changed(&bridge, "theme", serde_json::json!("dark"));
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        let warned = warnings(&collector);
        let name = &bridge.gadget_id;
        assert!(
            warned.iter().any(|message| message.contains(name.as_str())
                && message.contains("setting")
                && message.contains("theme")
                && message.contains("gadget-events")),
            "a warning names the gadget, the event and the missing export: {warned:?}"
        );
    }

    /// A warning for a background event that the component cannot take
    /// names the kind of event and what identifies it.
    fn warning_for_background_event(event: Event) -> Vec<String> {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = collecting_bridge("lifecycle-only-gadget", tmp.path());
        let lane = bridge.lane().expect("an enabled gadget has a lane");

        lane.enqueue(Queued { event, stamp: None });
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        warnings(&collector)
    }

    #[test]
    fn a_tick_for_a_component_without_gadget_events_warns_with_its_timer_key() {
        let warned = warning_for_background_event(Event::Tick("fast".to_owned()));

        assert!(
            warned
                .iter()
                .any(|message| message.contains("timer \"fast\"")),
            "{warned:?}"
        );
    }

    #[test]
    fn a_component_with_only_lifecycle_and_query_answers_searches_and_actions() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("query-only-gadget", tmp.path());

        let response = ErasedSearch::search(&bridge, "ping", None).expect("a response");
        let GadgetResponse::Results(rows) = response else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "pong");
        assert_eq!(
            ErasedSearch::execute(&bridge, "dismiss").expect("runs"),
            NativeOutcome::dismiss()
        );
        assert!(ErasedSearch::execute(&bridge, "other").is_err());
        // A press the component's `update` has no use for answers nothing.
        assert_eq!(
            Gadget::handle_shortcut(&bridge, "id").expect("the press is taken"),
            NativeOutcome::none()
        );
    }

    #[test]
    fn a_stats_item_answers_the_facts_of_the_tree() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("query-only-gadget", tmp.path());

        let rows = Gadget::stats(&bridge, "facts").expect("a valid tree");

        assert_eq!(
            rows,
            vec![crate::gadgets::StatLine {
                label: "Count".to_owned(),
                value: "3".to_owned()
            }]
        );
    }

    #[test]
    fn a_stats_tree_with_another_root_is_the_items_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("query-only-gadget", tmp.path());

        let error = Gadget::stats(&bridge, "stack").expect_err("the host refuses the tree");

        let text = format!("{error:#}");
        assert!(
            text.contains("a tree the host refused") && text.contains("ts.facts"),
            "{text}"
        );
    }

    #[test]
    fn a_stats_tree_the_host_repairs_gives_its_rows_and_a_warn_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("query-only-gadget", tmp.path());
        Gadget::enable(&bridge).expect("the fixture enables");

        let rows = Gadget::stats(&bridge, "many").expect("a repaired tree");

        assert_eq!(rows.len(), 64);
        let warned: Vec<String> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.stats")
            .map(|record| record.message.clone())
            .filter(|message| message.starts_with("repaired the stats tree"))
            .collect();
        assert_eq!(warned.len(), 1, "{warned:?}");
        assert!(warned[0].contains("64 are kept"), "{warned:?}");
    }

    #[test]
    fn a_time_fact_is_a_row_of_text_by_its_style() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("query-only-gadget", tmp.path());

        let rows = Gadget::stats(&bridge, "times").expect("a valid tree");

        let values: Vec<&str> = rows.iter().map(|row| row.value.as_str()).collect();
        assert_eq!(values, ["2024-01-02 03:04:05 UTC", "2024-01-02"]);
    }

    /// The query and the prefix of the host's request reach the guest's
    /// `query.answer` as one request record.
    #[test]
    fn a_query_receives_its_request_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("query-only-gadget", tmp.path());

        let response = ErasedSearch::search(&bridge, "echo", Some("zz:")).expect("a response");
        let GadgetResponse::Results(rows) = response else {
            panic!("rows expected");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "echo|zz:");
    }

    #[test]
    fn may_offer_inline_follows_the_inline_view_permission() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let permitted =
            bridge_with_manifest_extra("[permissions]\ninline-view = true\n", tmp.path());
        let plain = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

        assert!(Gadget::may_offer_inline(&permitted));
        assert!(!Gadget::may_offer_inline(&plain));
    }

    /// Two searches of a gadget that may show an inline view, made in the
    /// orders `first` and `second`: `first` registers with the instance,
    /// then `second`, while the test holds the store, so both wait for it
    /// when they are not skipped at once. The answers of both.
    fn two_searches_in_order(
        first: SearchOrder,
        second: SearchOrder,
    ) -> (Option<GadgetResponse>, Option<GadgetResponse>) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = Arc::new(bridge_with_manifest_extra(
            "[permissions]\ninline-view = true\n",
            tmp.path(),
        ));
        Gadget::enable(&*bridge).expect("enables");
        let instance = bridge.slot.current_instance().expect("the gadget runs");
        let (registered_tx, registered) = std::sync::mpsc::channel();
        let registered_tx = Mutex::new(registered_tx);
        *instance.search_registered.lock().expect("not poisoned") = Some(Box::new(move || {
            crate::best_effort::discard(
                registered_tx.lock().expect("not poisoned").send(()),
                "the test listens until both searches registered",
            );
        }));
        let wait = std::time::Duration::from_secs(10);
        let search = |order: SearchOrder| {
            let bridge = Arc::clone(&bridge);
            std::thread::spawn(move || ErasedSearch::search_ordered(&*bridge, "q", None, order))
        };

        let store = instance.store.lock().expect("store not poisoned");
        let first = search(first);
        registered
            .recv_timeout(wait)
            .expect("the first search registers");
        let second = search(second);
        registered
            .recv_timeout(wait)
            .expect("the second search registers");
        drop(store);

        let first = first.join().expect("the first search does not panic");
        let second = second.join().expect("the second search does not panic");
        bridge.disable();
        (first, second)
    }

    /// What the minimal gadget answers when it is asked.
    fn answered(response: &Option<GadgetResponse>) -> bool {
        matches!(
            response,
            Some(GadgetResponse::WithInline {
                inline: crate::commands::types::InlineAnswer::None,
                results: None,
            })
        )
    }

    /// The orders of three searches of the host, oldest first: two of one
    /// generation, then the keystroke search of the next one.
    fn three_host_orders() -> [SearchOrder; 3] {
        let store = crate::entry_store::EntryStore::new();
        let earlier = store.begin_search();
        let later = store.begin_search();
        [
            SearchOrder::Host {
                generation: earlier,
                sequence: 1,
            },
            SearchOrder::Host {
                generation: earlier,
                sequence: 2,
            },
            SearchOrder::Host {
                generation: later,
                sequence: 0,
            },
        ]
    }

    /// A search that a newer one overtook while it waited for the store was
    /// not asked. For a gadget that may show an inline view, an answer
    /// without one would take the view on screen back.
    #[test]
    fn an_overtaken_search_of_an_inline_gadget_answers_nothing() {
        let [older, _, newer] = three_host_orders();

        let (first, second) = two_searches_in_order(older, newer);

        assert!(first.is_none(), "the overtaken search answered {first:?}");
        assert!(answered(&second), "{second:?}");
    }

    /// A search of an older generation that reaches the gadget after a
    /// newer one, as one a stale fan-out or refresh still makes, is the
    /// one skipped.
    #[test]
    fn a_search_of_an_older_generation_that_comes_later_answers_nothing() {
        let [older, _, newer] = three_host_orders();

        let (first, second) = two_searches_in_order(newer, older);

        assert!(answered(&first), "the newer search answered {first:?}");
        assert!(second.is_none(), "the older search answered {second:?}");
    }

    #[test]
    fn of_two_refreshes_of_one_generation_the_later_one_answers() {
        let [earlier, later, _] = three_host_orders();

        let (first, second) = two_searches_in_order(later, earlier);

        assert!(answered(&first), "the later refresh answered {first:?}");
        assert!(second.is_none(), "the earlier refresh answered {second:?}");
    }

    #[test]
    fn a_search_outside_the_hosts_order_is_not_skipped() {
        let [order, _, _] = three_host_orders();

        let (first, second) = two_searches_in_order(SearchOrder::Latest, order);

        assert!(answered(&first), "{first:?}");
        assert!(answered(&second), "{second:?}");
    }

    #[test]
    fn a_search_outside_the_hosts_order_skips_no_other() {
        let [order, _, _] = three_host_orders();

        let (first, second) = two_searches_in_order(order, SearchOrder::Latest);

        assert!(answered(&first), "{first:?}");
        assert!(answered(&second), "{second:?}");
    }

    #[test]
    fn a_component_with_only_lifecycle_and_gadget_events_takes_a_press() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("events-only-gadget", tmp.path());

        assert_eq!(
            Gadget::handle_shortcut(&bridge, "open-settings").expect("the press is delivered"),
            NativeOutcome::open_settings()
        );
        assert!(Gadget::handle_shortcut(&bridge, "other").is_err());
        assert!(ErasedSearch::entries(&bridge).is_empty());
    }

    #[test]
    fn a_component_without_lifecycle_is_refused_naming_the_interface() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("no-lifecycle-gadget", tmp.path()).expect("bridge construction");

        let error = Gadget::enable(&bridge).expect_err("lifecycle is required");

        assert!(
            format!("{error:#}").contains(&format!(
                "the gadget does not export {}",
                wit_name("lifecycle")
            )),
            "{error:#}"
        );
    }

    #[test]
    fn an_export_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("changed-type-gadget", tmp.path()).expect("bridge construction");

        let error = Gadget::enable(&bridge).expect_err("the search type differs");

        let chain = format!("{error:#}");
        assert!(
            chain.contains(&format!("type-checking export {}", wit_name("query"))),
            "{chain}"
        );
    }

    #[test]
    fn a_lifecycle_with_the_hosts_name_and_another_type_is_refused_naming_the_interface() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge =
            test_bridge("changed-lifecycle-gadget", tmp.path()).expect("bridge construction");

        let error = Gadget::enable(&bridge).expect_err("the enable type differs");

        let chain = format!("{error:#}");
        assert!(
            chain.contains(&format!("type-checking export {}", wit_name("lifecycle"))),
            "{chain}"
        );
        assert!(!bridge.instance_is_some());
    }

    /// The requests fixture, which describes the prefix `rq:`, under
    /// `context`.
    fn bridge_describing_rq(
        context: Option<PrefixContext>,
        app_data_dir: &std::path::Path,
    ) -> WasmGadgetBridge {
        let bridge = test_bridge("requests-gadget", app_data_dir).expect("bridge construction");
        match context {
            Some(context) => bridge.with_prefix_context(context),
            None => bridge,
        }
    }

    fn bundled(prefixes: &[&str]) -> PrefixContext {
        PrefixContext::Other(prefixes.iter().map(|p| (*p).to_owned()).collect())
    }

    #[test]
    fn enable_refuses_a_prefix_under_a_bundled_one_names_it_and_tears_the_gadget_down() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_describing_rq(Some(bundled(&["rq"])), tmp.path());

        let error = Gadget::enable(&bridge).expect_err("`rq:` sits under `rq`");

        let text = format!("{error:#}");
        assert!(text.contains("`rq:`") && text.contains("`rq`"), "{text}");
        assert!(
            bridge.current_instance().is_none(),
            "the instance that described the prefix is gone"
        );
        assert!(Gadget::search_prefixes(&bridge).is_empty());
    }

    #[test]
    fn the_api_message_wins_over_a_prefix_under_a_bundled_one() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest("requests-gadget", tmp.path(), |manifest| {
            manifest.gadget.api = Some(api::GADGET_PACKAGE_API.newer_track());
        })
        .with_prefix_context(bundled(&["rq"]));

        let error = Gadget::enable(&bridge).expect_err("the next minor is newer");

        assert!(
            format!("{error:#}").contains("needs a newer version of Torchsnap"),
            "{error:#}"
        );
    }

    #[test]
    fn enable_accepts_the_same_prefix_as_a_bundled_gadget_and_unrelated_ones() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_describing_rq(Some(bundled(&["rq:", "x:"])), tmp.path());
        Gadget::enable(&bridge).expect("equal and unrelated prefixes enable");
        assert_eq!(&*Gadget::search_prefixes(&bridge), ["rq:"]);
    }

    #[test]
    fn a_bundled_gadget_is_not_checked_against_the_bundled_prefixes() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_describing_rq(Some(PrefixContext::Bundled), tmp.path());
        Gadget::enable(&bridge).expect("a bundled gadget is the reference");
    }

    #[test]
    fn a_bridge_without_a_prefix_context_checks_only_the_shape() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_describing_rq(None, tmp.path());
        Gadget::enable(&bridge).expect("`rq:` has a valid shape");
    }

    #[test]
    fn a_component_without_gadget_events_claims_no_prefix() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("lifecycle-only-gadget", tmp.path());
        assert!(Gadget::search_prefixes(&bridge).is_empty());
    }

    #[test]
    fn a_failure_to_instantiate_that_names_no_gadget_api_keeps_its_own_message() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge");

        let error = Gadget::enable(&bridge).expect_err("the guest enable fails");

        assert!(
            !format!("{error:#}").contains("version of Torchsnap"),
            "{error:#}"
        );
    }

    const TWO_SHORTCUTS: &str = "[shortcuts]\n\
        open-history = { label = \"Open History\", default = \"CmdOrCtrl+Shift+H\" }\n\
        quick-add = { label = \"Quick Add\", default = \"Alt+Q\" }\n";

    #[test]
    fn shortcuts_come_from_the_manifest() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

        let mut shortcuts = Gadget::shortcuts(&bridge);
        shortcuts.sort_by(|a, b| a.id.cmp(&b.id));
        let summary: Vec<_> = shortcuts
            .iter()
            .map(|s| (&*s.id, &*s.label, &*s.default_shortcut, &*s.settings_key))
            .collect();
        assert_eq!(
            summary,
            vec![
                (
                    "open-history",
                    "Open History",
                    "CmdOrCtrl+Shift+H",
                    "shortcut.open-history"
                ),
                ("quick-add", "Quick Add", "Alt+Q", "shortcut.quick-add"),
            ]
        );
    }

    #[test]
    fn a_manifest_without_shortcuts_declares_none() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
        assert!(Gadget::shortcuts(&bridge).is_empty());
    }

    #[test]
    fn shortcut_defaults_are_stored_under_the_keys_settings_pages_use() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_with_manifest_extra(TWO_SHORTCUTS, tmp.path());

        let store: Arc<dyn crate::settings::SettingsStore> = Arc::new(
            crate::settings::FileSettingsStore::open(tmp.path().join("settings.json"))
                .expect("opens settings"),
        );
        let prefix = "gadgets.minimal-gadget.";
        let init = SettingsInit::from_store(&store, prefix);
        Gadget::initialize_settings(&bridge, init).apply(&store, prefix);

        assert_eq!(
            store.get("gadgets.minimal-gadget.shortcut.open-history"),
            Some(serde_json::json!("CmdOrCtrl+Shift+H"))
        );
        assert_eq!(
            store.get("gadgets.minimal-gadget.shortcut.quick-add"),
            Some(serde_json::json!("Alt+Q"))
        );
    }

    /// The id of the press the shortcut fixture's guest saw last.
    fn last_press_seen_by_guest(bridge: &WasmGadgetBridge) -> serde_json::Value {
        let reply = bridge
            .current_instance()
            .expect("the gadget runs")
            .probe("last", "")
            .expect("the call does not trap")
            .expect("the fixture answers `last`");
        serde_json::from_str(&reply).expect("the fixture answers JSON")
    }

    #[test]
    fn a_shortcut_press_reaches_the_gadget_and_returns_its_outcome() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
        Gadget::enable(&bridge).expect("the fixture enables");
        assert_eq!(last_press_seen_by_guest(&bridge), "none");

        let outcome =
            Gadget::handle_shortcut(&bridge, "open-history").expect("the press is delivered");

        assert_eq!(outcome, NativeOutcome::open_settings());
        assert_eq!(last_press_seen_by_guest(&bridge), "open-history");
    }

    #[test]
    fn a_press_the_gadget_answers_with_nothing_returns_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
        Gadget::enable(&bridge).expect("the fixture enables");

        let outcome =
            Gadget::handle_shortcut(&bridge, "quick-add").expect("the press is delivered");

        assert_eq!(outcome, NativeOutcome::none());
        assert_eq!(last_press_seen_by_guest(&bridge), "quick-add");
    }

    #[test]
    fn a_gadget_error_on_a_press_is_returned() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");
        Gadget::enable(&bridge).expect("the fixture enables");

        let error = Gadget::handle_shortcut(&bridge, "refuse")
            .expect_err("the guest refuses this shortcut");

        assert!(format!("{error:#}").contains("refused"), "{error:#}");
    }

    #[test]
    fn a_press_on_a_disabled_gadget_is_an_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("shortcut-gadget", tmp.path()).expect("bridge construction");

        assert!(Gadget::handle_shortcut(&bridge, "open-history").is_err());
    }

    #[test]
    fn new_builds_app_icon_resolver_iff_icon_cache_provisioned() {
        let tmp = tempfile::tempdir().expect("tempdir");

        let without_cache = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
        assert!(!without_cache.has_app_icon_resolver());

        let caps_with_cache = Arc::new(crate::caps::ProvisionedCaps {
            icon_cache: Some(Arc::new(crate::caps::IconCacheCap::new(
                tmp.path().join("icon-cache"),
            ))),
            ..test_caps_inner()
        });
        let with_cache = test_bridge_with_caps("minimal-gadget", tmp.path(), caps_with_cache)
            .expect("bridge construction");
        assert!(with_cache.has_app_icon_resolver());
    }

    #[test]
    fn new_surfaces_compile_errors() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bad_gadget_dir = tmp.path().join("bad-gadget");
        std::fs::create_dir_all(&bad_gadget_dir).expect("mkdir");
        std::fs::write(
            bad_gadget_dir.join("manifest.toml"),
            r#"
[gadget]
id = "bad-gadget"
name = "Bad Gadget"
description = "broken wasm"
version = "0.0.0"
wasm = "bad.wasm"
icon = "heroicons:x-mark"
"#,
        )
        .expect("write manifest");
        std::fs::write(bad_gadget_dir.join("bad.wasm"), b"not a wasm file at all")
            .expect("write bad wasm");

        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&bad_gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        let app_data = tempfile::tempdir().expect("tempdir");

        let result = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data.path(),
            test_caps(),
        );
        // Construction is lazy — the error surfaces on first
        // acquire/instantiate, not at bridge construction time.
        let bridge = result.expect("lazy construction succeeds");
        assert!(bridge.ensure_instance().is_err());
    }

    #[test]
    fn cap_requests_surfaces_missing_migration_file() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let gadget_dir = tmp.path().join("sql-gadget");
        std::fs::create_dir_all(&gadget_dir).expect("mkdir");

        // Copy the minimal-gadget wasm so the compile step
        // passes; we want the migration-read step to fail.
        let wasm_src =
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
        std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

        std::fs::write(
            gadget_dir.join("manifest.toml"),
            r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "missing migration"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
        )
        .expect("write manifest");

        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();

        let result = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source);
        let err = result.err().expect("missing migration file must error");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("001_init.sql"),
            "error should name the missing migration (got: {msg})"
        );
    }

    /// The SQL storage request carries the bound of `[storage.sql]
    /// max-size`, held to the host's cap.
    #[test]
    fn cap_requests_carry_the_manifest_s_database_bound() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bound_of = |max_size: &str| {
            let gadget_dir = tmp.path().join(format!("sql-gadget-{}", max_size.len()));
            std::fs::create_dir_all(&gadget_dir).expect("mkdir");
            std::fs::copy(
                std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
                gadget_dir.join("minimal_gadget.wasm"),
            )
            .expect("copy wasm");
            std::fs::write(
                gadget_dir.join("manifest.toml"),
                format!(
                    r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "a bound"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"

[storage.sql]
migrations = []
{max_size}
"#
                ),
            )
            .expect("write manifest");
            let source: Arc<dyn GadgetSource + Send + Sync> =
                Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
            let manifest = source.manifest().clone();
            let requests = WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source)
                .expect("the requests build");
            requests
                .into_iter()
                .find_map(|request| match request {
                    crate::caps::CapRequest::SqlStorage { config } => Some(config.max_bytes),
                    _ => None,
                })
                .expect("a SQL storage request")
        };

        assert_eq!(
            bound_of(""),
            torchsnap_gadget_manifest::storage::DEFAULT_DATABASE_BYTES
        );
        assert_eq!(bound_of(r#"max-size = "1 GiB""#), 1024 * 1024 * 1024);
        assert_eq!(
            bound_of(r#"max-size = "64 GiB""#),
            torchsnap_gadget_manifest::storage::MAX_DATABASE_BYTES
        );
    }

    /// The cap requests of a gadget directory that holds the minimal
    /// component and `manifest_tail` after the `[gadget]` table.
    fn requests_for_manifest(manifest_tail: &str) -> Vec<crate::caps::CapRequest> {
        let tmp = tempfile::tempdir().expect("tempdir");
        let gadget_dir = tmp.path().join("requests-gadget");
        std::fs::create_dir_all(&gadget_dir).expect("mkdir");
        std::fs::copy(
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm"),
            gadget_dir.join("minimal_gadget.wasm"),
        )
        .expect("copy wasm");
        std::fs::write(
            gadget_dir.join("manifest.toml"),
            format!(
                "[gadget]\nid = \"requests-gadget\"\nname = \"Requests\"\n\
                 description = \"asks for caps\"\nversion = \"0.0.0\"\n\
                 wasm = \"minimal_gadget.wasm\"\nicon = \"heroicons:circle-stack\"\n{manifest_tail}"
            ),
        )
        .expect("write manifest");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        WasmGadgetBridge::cap_requests_from_manifest(&manifest, &*source)
            .expect("the requests build")
    }

    #[test]
    fn a_storage_table_alone_asks_for_sql_storage() {
        let requests = requests_for_manifest("\n[storage.sql]\nmigrations = []\n");
        assert!(
            requests
                .iter()
                .any(|request| matches!(request, crate::caps::CapRequest::SqlStorage { .. })),
            "{} requests",
            requests.len()
        );
    }

    #[test]
    fn a_manifest_without_a_storage_table_asks_for_no_sql_storage() {
        let requests = requests_for_manifest("");
        assert!(
            !requests
                .iter()
                .any(|request| matches!(request, crate::caps::CapRequest::SqlStorage { .. })),
        );
    }

    #[test]
    fn every_wasm_gadget_asks_for_settings_and_frecency() {
        for tail in ["", "\n[permissions]\nclipboard = true\n"] {
            let requests = requests_for_manifest(tail);
            assert!(
                requests
                    .iter()
                    .any(|request| matches!(request, crate::caps::CapRequest::Settings)),
                "{tail:?}: no settings request"
            );
            assert!(
                requests
                    .iter()
                    .any(|request| matches!(request, crate::caps::CapRequest::Frecency)),
                "{tail:?}: no frecency request"
            );
        }
    }

    #[test]
    fn the_app_icons_key_asks_for_the_icon_cache() {
        let with = requests_for_manifest("\n[permissions]\napp-icons = true\n");
        assert!(
            with.iter()
                .any(|request| matches!(request, crate::caps::CapRequest::IconCache))
        );
        let without = requests_for_manifest("");
        assert!(
            !without
                .iter()
                .any(|request| matches!(request, crate::caps::CapRequest::IconCache))
        );
    }

    #[test]
    fn ensure_instance_creates_and_is_idempotent() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

        let first = bridge.ensure_instance().expect("first ensure");
        assert!(bridge.instance_is_some());

        let second = bridge.ensure_instance().expect("second ensure");
        assert!(
            Arc::ptr_eq(&first, &second),
            "repeated ensure_instance should return the same Arc"
        );
    }

    #[test]
    fn take_instance_clears_slot() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

        assert!(bridge.take_instance().is_none());

        bridge.ensure_instance().expect("create instance");
        assert!(bridge.instance_is_some());

        assert!(bridge.take_instance().is_some());
        assert!(!bridge.instance_is_some());
    }

    #[test]
    fn re_instantiate_after_take_produces_new_instance() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

        // Keep `first` alive across the comparison. Its `ArcInner`
        // slot stays occupied, so the allocator must hand `second`
        // a different address — making `Arc::ptr_eq` a well-defined
        // identity check. Dropping `first` before re-ensuring would
        // free the slot and let the allocator legally reuse the
        // same address, turning this into an allocator-dependent
        // flake rather than a real invariant.
        let first = bridge.ensure_instance().expect("first ensure");
        let _ = bridge.take_instance();
        let second = bridge.ensure_instance().expect("second ensure");

        assert!(
            !Arc::ptr_eq(&first, &second),
            "re-instantiation should produce a distinct Arc"
        );
    }

    #[test]
    fn guest_enable_failure_reports_err() {
        // The fixture's guest `enable()` returns `Err`, which is
        // the signal `Gadget::enable` uses to tear the slot back
        // down.
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge construction");

        let instance = bridge.ensure_instance().expect("instantiate");
        assert!(instance.enable().is_err());

        drop(instance);
        assert!(bridge.take_instance().is_some());
        assert!(!bridge.instance_is_some());
    }

    #[test]
    fn guest_enable_failure_carries_the_gadgets_message() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("failing-enable-gadget", tmp.path()).expect("bridge construction");

        let error = bridge
            .ensure_instance()
            .expect("instantiate")
            .enable()
            .expect_err("the fixture's enable fails");

        assert_eq!(
            error
                .downcast_ref::<crate::gadgets::GadgetMessage>()
                .map(|m| m.0.as_str()),
            Some("failing-enable-gadget: enable() intentionally fails")
        );
        assert!(format!("{error:#}").starts_with("gadget enable() returned error: "));
    }

    /// The launcher footer shows this error as `Display` words it: the
    /// whole chain. A trap gives the footer one line, the step and the
    /// trap itself, which is the `unreachable` instruction a guest
    /// panic executes. The backtrace goes to the console record of the
    /// call. The panic message goes to the guest's stderr and is in
    /// neither.
    #[test]
    fn a_trap_during_execute_gives_the_footer_one_line_and_the_log_the_backtrace() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");

        let error = bridge
            .ensure_instance()
            .expect("instantiate")
            .update(&[act("anything")])
            .expect_err("the fixture's execute traps");

        let footer = format!("{error:#}");
        assert_eq!(
            footer,
            "call the gadget's update(): wasm trap: wasm `unreachable` instruction executed"
        );
        let failed = error
            .chain()
            .find_map(|link| link.downcast_ref::<crate::wasm::runtime::instance::GuestCallFailed>())
            .expect("the error carries the typed failure");
        assert_eq!(failed.trap(), Some(wasmtime::Trap::UnreachableCodeReached));
        let record = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.update")
            .expect("the call writes its record");
        assert_eq!(record.level, Level::Error);
        let backtrace = record
            .fields
            .iter()
            .find(|(key, _)| key == "trap")
            .map(|(_, value)| value.to_string())
            .expect("the record carries the trap");
        assert!(
            backtrace.contains("wasm backtrace") && backtrace.contains("execute"),
            "{backtrace}"
        );
    }

    /// The finish of a successful execute is an info record. At the level of
    /// info the file takes it, and it must not say what the person typed.
    #[test]
    fn an_action_that_works_names_no_command_in_the_file_at_level_debug() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        collector.set_enabled(false);
        collector.set_file_level(Level::Debug);
        let seen: Arc<Mutex<Vec<crate::console::FileRecord>>> = Arc::default();
        let sink = Arc::clone(&seen);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock().expect("never poisoned").push(record.clone());
        }));
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");

        bridge
            .ensure_instance()
            .expect("instantiate")
            .update(&[act("secret-command")])
            .expect("the minimal gadget takes the action")
            .expect("the minimal gadget answers");

        let records = seen.lock().expect("never poisoned").clone();
        let record = records
            .iter()
            .find(|record| record.target == "gadget.update")
            .expect("the finish reaches the file at level debug");
        assert_eq!(record.level, Level::Debug);
        assert!(
            !format!("{records:?}").contains("secret-command"),
            "{records:?}"
        );
    }

    /// ADR 0101: with the console off, the trap's backtrace still reaches
    /// the log file, and what the person typed does not.
    #[test]
    fn a_trap_with_the_console_off_reaches_the_file_with_its_backtrace_and_without_the_command() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-execute-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        collector.set_enabled(false);
        let seen: Arc<Mutex<Vec<crate::console::FileRecord>>> = Arc::default();
        let sink = Arc::clone(&seen);
        assert!(collector.set_file_mirror(move |record| {
            sink.lock().expect("never poisoned").push(record.clone());
        }));
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");

        bridge
            .ensure_instance()
            .expect("instantiate")
            .update(&[act("secret-command")])
            .expect_err("the fixture's execute traps");

        let records = seen.lock().expect("never poisoned").clone();
        let record = records
            .iter()
            .find(|record| record.target == "gadget.update")
            .expect("the trap reaches the file mirror");
        assert_eq!(record.level, Level::Error);
        let backtrace = &record
            .fields
            .iter()
            .find(|(key, _)| *key == "trap")
            .expect("trap")
            .1;
        assert!(backtrace.contains("wasm backtrace"), "{backtrace}");
        assert!(!backtrace.contains('\n'));
        assert!(
            !format!("{records:?}").contains("secret-command"),
            "{records:?}"
        );
    }

    /// The fixture that traps in any call on demand, enabled once.
    fn enabled_trapping_calls(
        tmp: &std::path::Path,
    ) -> (WasmGadgetBridge, Arc<WasmGadgetInstance>) {
        let bridge = test_bridge("trapping-calls-gadget", tmp).expect("bridge");
        bridge.enable().expect("the fixture enables");
        let instance = bridge
            .current_instance()
            .expect("enabled gadget has an instance");
        (bridge, instance)
    }

    #[test]
    fn the_trapping_calls_fixture_counts_its_enables_and_answers_normal_calls() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, instance) = enabled_trapping_calls(tmp.path());

        let count = instance
            .probe("count", "{}")
            .expect("the call does not trap")
            .expect("the gadget answers");

        assert_eq!(count, "1");
        bridge.disable();
    }

    // -----------------------------------------------------
    // A crashed gadget turns itself off
    // -----------------------------------------------------

    /// Causes the crash hook was called with.
    type Causes = Arc<Mutex<Vec<String>>>;

    /// The fixture, enabled, with a crash hook that records its causes.
    fn crashing_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, Causes) {
        let (bridge, _instance) = enabled_trapping_calls(tmp);
        let causes = Causes::default();
        let sink = Arc::clone(&causes);
        bridge.set_crash_hook(Arc::new(move |cause| {
            sink.lock().expect("not poisoned").push(cause);
            true
        }));
        (bridge, causes)
    }

    /// The gadget crashed once: its instance is gone, the host heard
    /// of it once, and no scheduler is left.
    fn assert_turned_off(bridge: &WasmGadgetBridge, causes: &Causes) {
        assert!(
            !bridge.instance_is_some(),
            "the crashed instance is dropped"
        );
        let causes = causes.lock().expect("not poisoned");
        assert_eq!(causes.len(), 1, "the host hears of the crash once");
        assert!(causes[0].contains("unreachable"), "{}", causes[0]);
        assert!(
            bridge
                .slot
                .scheduler_handle
                .lock()
                .expect("not poisoned")
                .is_none(),
            "no scheduler is left"
        );
    }

    fn a_trap_turns_the_gadget_off(call: impl FnOnce(&WasmGadgetBridge)) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());

        call(&bridge);

        assert_turned_off(&bridge, &causes);
    }

    #[test]
    fn a_trap_in_search_turns_the_gadget_off() {
        a_trap_turns_the_gadget_off(|bridge| {
            assert!(bridge.search("trap", None).is_none());
        });
    }

    #[test]
    fn a_trap_in_execute_turns_the_gadget_off() {
        a_trap_turns_the_gadget_off(|bridge| {
            bridge.execute("trap").expect_err("the call traps");
        });
    }

    #[test]
    fn a_trap_in_a_shortcut_press_turns_the_gadget_off() {
        a_trap_turns_the_gadget_off(|bridge| {
            bridge.handle_shortcut("trap").expect_err("the call traps");
        });
    }

    #[test]
    fn a_trap_in_a_setting_change_turns_the_gadget_off() {
        a_trap_turns_the_gadget_off(|bridge| {
            // The change is queued and the call runs on the lane's thread.
            let lane = bridge.lane().expect("an enabled gadget has a lane");
            bridge.setting_changed("trap", serde_json::json!(1));
            assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        });
    }

    // -----------------------------------------------------
    // A gadget that runs past its time limit
    // -----------------------------------------------------

    /// The bounds fixture, enabled, under limits that stop a loop within
    /// a fraction of a second, with a crash hook that records its causes.
    fn looping_bridge(tmp: &std::path::Path) -> (Arc<WasmGadgetBridge>, Causes) {
        let limits = crate::wasm::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(100),
            long: std::time::Duration::from_millis(300),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        };
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("bounds-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let bridge = WasmGadgetBridge::new(
            manifest,
            WasmRuntime::with_limits(limits).expect("runtime"),
            LogContext::test_context(),
            source,
            tmp,
            test_caps(),
        )
        .expect("bridge");
        bridge.enable().expect("the fixture enables");
        let causes = Causes::default();
        let sink = Arc::clone(&causes);
        bridge.set_crash_hook(Arc::new(move |cause| {
            sink.lock().expect("not poisoned").push(cause);
            true
        }));
        (Arc::new(bridge), causes)
    }

    /// Runs `work` on its own thread and gives it ten seconds, so a call
    /// that nothing stops fails its test and does not hang the run.
    pub(super) fn finishes_within_ten_seconds(work: impl FnOnce() + Send + 'static) {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            work();
            crate::best_effort::discard(
                sender.send(()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the call did not return in time");
    }

    /// The bounds fixture under the default limits, enabled, whose disable
    /// waits 200 ms for a running call before it cuts it, with the records
    /// it writes and the causes a crash hook hears.
    fn cutting_bridge(
        tmp: &std::path::Path,
    ) -> (Arc<WasmGadgetBridge>, crate::console::Collector, Causes) {
        cutting_bridge_under(tmp, test_runtime())
    }

    /// [`cutting_bridge`] on `runtime`.
    fn cutting_bridge_under(
        tmp: &std::path::Path,
        runtime: Arc<WasmRuntime>,
    ) -> (Arc<WasmGadgetBridge>, crate::console::Collector, Causes) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("bounds-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(manifest, runtime, context, source, tmp, test_caps())
            .expect("bridge")
            .with_teardown_times(
                std::time::Duration::from_millis(200),
                std::time::Duration::from_secs(1),
            );
        bridge.enable().expect("the fixture enables");
        let causes = Causes::default();
        let sink = Arc::clone(&causes);
        bridge.set_crash_hook(Arc::new(move |cause| {
            sink.lock().expect("not poisoned").push(cause);
            true
        }));
        (Arc::new(bridge), collector, causes)
    }

    #[test]
    fn a_disable_cuts_a_looping_action_once_the_idle_wait_is_over() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, causes) = cutting_bridge(tmp.path());
        let instance = bridge.current_instance().expect("an instance");

        let running = Arc::clone(&bridge);
        let action = std::thread::spawn(move || ErasedSearch::execute(&*running, "loop"));
        let waiting_since = std::time::Instant::now();
        while instance.running_for().is_none() {
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the loop never started"
            );
            std::thread::yield_now();
        }
        let disabling = std::time::Instant::now();
        let turning_off = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || turning_off.disable());

        assert!(
            disabling.elapsed() < std::time::Duration::from_secs(5),
            "the cut ends the loop long before its 10 s limit: {:?}",
            disabling.elapsed()
        );
        let answer = action.join().expect("the action thread ends");
        assert!(answer.is_err(), "the cut call has no answer");
        assert!(!bridge.instance_is_some(), "the instance is gone");
        assert!(
            causes.lock().expect("not poisoned").is_empty(),
            "a user's disable is not a crash"
        );
        let warned = warnings(&collector);
        assert!(
            warned
                .iter()
                .any(|message| message.contains("did not stop in time")),
            "{warned:?}"
        );
    }

    /// A direct `search` is no job of the lane, so the lane is idle while it
    /// loops. The disable still sees the running call, waits the idle wait
    /// and cuts it, where it would otherwise wait for the call limit.
    #[test]
    fn a_disable_cuts_a_looping_direct_search_once_the_idle_wait_is_over() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let slow_limits = crate::wasm::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(8),
            ..Default::default()
        };
        let (bridge, _collector, causes) = cutting_bridge_under(
            tmp.path(),
            WasmRuntime::with_limits(slow_limits).expect("runtime"),
        );
        let instance = bridge.current_instance().expect("an instance");

        let looping = Arc::clone(&bridge);
        let search = std::thread::spawn(move || looping.search("loop", None));
        let waiting_since = std::time::Instant::now();
        while instance.store.try_lock().is_ok() {
            assert!(
                !search.is_finished(),
                "the search ended without ever holding the store"
            );
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the search never took the store"
            );
            std::thread::yield_now();
        }
        let disabling = std::time::Instant::now();
        let turning_off = Arc::clone(&bridge);
        std::thread::spawn(move || turning_off.disable());
        let ended = search.join().expect("search thread ends");

        assert!(ended.is_none(), "the cut call has no answer");
        assert!(
            disabling.elapsed() < std::time::Duration::from_secs(5),
            "the cut ends the loop long before its call limit: {:?}",
            disabling.elapsed()
        );
        assert!(
            causes.lock().expect("not poisoned").is_empty(),
            "a user's disable is not a crash"
        );
    }

    // ---- the published catalog ---------------------------

    /// The ids of the entries `bridge` answers the catalog search with.
    fn catalog_ids(bridge: &WasmGadgetBridge) -> Vec<String> {
        ErasedSearch::entries(bridge)
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    }

    fn catalog_bridge(tmp: &std::path::Path) -> (WasmGadgetBridge, crate::console::Collector) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("catalog-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge =
            WasmGadgetBridge::new(manifest, test_runtime(), context, source, tmp, test_caps())
                .expect("bridge");
        Gadget::enable(&bridge).expect("the fixture enables");
        (bridge, collector)
    }

    fn catalog_records(collector: &crate::console::Collector, level: Level) -> Vec<String> {
        collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.catalog" && record.level == level)
            .map(|record| record.message.clone())
            .collect()
    }

    #[test]
    fn the_catalog_published_at_enable_is_the_list_the_host_matches() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());

        let entries = ErasedSearch::entries(&bridge);

        assert_eq!(entries.len(), 1);
        let greet = &entries[0];
        assert_eq!(greet.id, "greet");
        assert_eq!(greet.title, "Say Hello");
        assert_eq!(greet.subtitle.as_deref(), Some("Hello World WASM gadget"));
        assert_eq!(
            greet.icon,
            Some(crate::commands::types::EntryIcon::HeroIcon(
                "hand-raised".into()
            ))
        );
        assert_eq!(greet.keywords, ["hello", "greet", "test"]);
        assert_eq!(
            greet.actions.primary,
            Some(crate::commands::types::Action::labeled(
                "Run",
                "\"Greet\"".to_owned()
            ))
        );
        bridge.disable();
    }

    #[test]
    fn the_catalog_answers_while_a_start_builds_its_instance() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        bridge.disable();
        let (entered, building) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let released = Mutex::new(released);
        *bridge.slot.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
            crate::best_effort::discard(entered.send(()), "the test may have stopped listening");
            crate::best_effort::discard(
                released.lock().expect("not poisoned").recv(),
                "a test that failed drops the release",
            );
        }));
        let bridge = Arc::new(bridge);
        let starting = Arc::clone(&bridge);
        let start = std::thread::spawn(move || Gadget::enable(&*starting));
        building
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the start builds an instance");
        let asking = Arc::clone(&bridge);

        let listed = answers_within_three_seconds(move || ErasedSearch::entries(&*asking));

        assert!(listed.is_empty(), "no instance is in the slot yet");
        release.send(()).expect("the start waits");
        start
            .join()
            .expect("the start does not panic")
            .expect("enables");
        assert_eq!(catalog_ids(&bridge), ["greet"]);
        bridge.disable();
    }

    #[test]
    fn a_publish_from_search_replaces_the_list() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());

        assert!(bridge.search("replace", None).is_none());

        assert_eq!(catalog_ids(&bridge), ["replaced"]);
        bridge.disable();
    }

    #[test]
    fn a_publish_from_an_update_replaces_the_list() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        let lane = bridge.lane().expect("an enabled gadget has a lane");

        bridge.setting_changed("publish_key", serde_json::json!("b"));
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        assert_eq!(catalog_ids(&bridge), ["b"]);
        bridge.disable();
    }

    #[test]
    fn an_empty_publish_clears_the_list() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());

        bridge.search("clear", None);

        assert!(catalog_ids(&bridge).is_empty());
        bridge.disable();
    }

    #[test]
    fn a_refused_publish_keeps_the_list_and_the_gadget_running() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = catalog_bridge(tmp.path());

        bridge.search("refuse", None);

        assert_eq!(catalog_ids(&bridge), ["greet"]);
        let warnings = catalog_records(&collector, Level::Warn);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("ts.results"), "{}", warnings[0]);
        assert!(bridge.instance_is_some(), "a refusal is no crash");
        bridge.disable();
    }

    /// Pins that of 100 publishes in one call the last is the list the host
    /// keeps.
    #[test]
    fn a_flood_of_publishes_ends_with_the_last_list() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());

        bridge.search("flood", None);

        assert_eq!(catalog_ids(&bridge), ["flood-99"]);
        assert!(bridge.instance_is_some(), "the call ended inside its limit");
        bridge.disable();
    }

    #[test]
    fn a_disable_drops_the_list_and_the_next_enable_publishes_again() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        bridge.search("replace", None);

        bridge.disable();
        assert!(
            catalog_ids(&bridge).is_empty(),
            "a stopped gadget has no list"
        );

        Gadget::enable(&bridge).expect("enables again");
        assert_eq!(
            catalog_ids(&bridge),
            ["greet"],
            "the new instance published"
        );
        bridge.disable();
    }

    #[test]
    fn a_crash_drops_the_list() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        bridge.set_crash_hook(Arc::new(|_cause| true));
        assert_eq!(catalog_ids(&bridge), ["greet"]);

        assert!(bridge.search("trap", None).is_none());

        assert!(!bridge.instance_is_some(), "the trap took the instance");
        assert!(catalog_ids(&bridge).is_empty());
    }

    #[test]
    fn a_publish_into_a_replaced_instance_does_not_reach_the_new_one() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        let old = bridge.current_instance().expect("an instance");
        bridge.disable();
        Gadget::enable(&bridge).expect("enables again");

        old.with_state_mut(|state| {
            let catalog = state.published.clone().expect("the old store");
            catalog.replace(
                &torchsnap_gadget_ui::model::encode_catalog::<&str>(
                    &[torchsnap_gadget_ui::ui::item("late", "Late")],
                    |m| Ok((*m).to_owned()),
                )
                .tree,
                None,
            );
        });

        assert_eq!(catalog_ids(&bridge), ["greet"]);
        bridge.disable();
    }

    /// A bounds-gadget bridge whose lane runs a looping action, with the busy
    /// times scaled down to `busy`. Returns once the call has run for longer
    /// than `busy`.
    fn bridge_behind_a_busy_lane(
        tmp: &std::path::Path,
        busy: std::time::Duration,
    ) -> Arc<WasmGadgetBridge> {
        let (bridge, _collector, _causes) = cutting_bridge(tmp);
        let bridge = Arc::new(
            Arc::try_unwrap(bridge)
                .unwrap_or_else(|_| panic!("the bridge has one owner"))
                .with_busy_times(busy)
                .with_teardown_times(
                    std::time::Duration::from_secs(5),
                    std::time::Duration::from_secs(1),
                ),
        );
        let instance = bridge.current_instance().expect("an instance");
        let running = Arc::clone(&bridge);
        std::thread::spawn(move || ErasedSearch::execute(&*running, "loop"));
        let waiting_since = std::time::Instant::now();
        while !instance.running_for().is_some_and(|spent| spent > busy) {
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the loop never ran for {busy:?}"
            );
            std::thread::yield_now();
        }
        bridge
    }

    /// Runs `work` on its own thread and gives it three seconds.
    fn answers_within_three_seconds<T: Send + 'static>(
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::best_effort::discard(
                sender.send(work()),
                "the test gave up waiting and dropped the receiver",
            );
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("the call waited behind the busy lane")
    }

    #[test]
    fn a_search_is_skipped_while_the_lane_call_has_run_too_long() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
        let searching = Arc::clone(&bridge);

        let answer = answers_within_three_seconds(move || searching.search("anything", None));

        assert!(answer.is_none(), "a skipped search gives no answer");
        bridge.disable();
    }

    #[test]
    fn the_published_list_answers_while_the_lane_call_runs_long() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
        let asking = Arc::clone(&bridge);

        let listed = answers_within_three_seconds(move || ErasedSearch::entries(&*asking));

        let titles: Vec<&str> = listed.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Bounded"],
            "the entry bounds-gadget published at enable"
        );
        bridge.disable();
    }

    #[test]
    fn a_quit_cuts_a_call_that_ran_too_long_without_waiting_for_it() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
        let started = std::time::Instant::now();
        let quitting = Arc::clone(&bridge);

        answers_within_three_seconds(move || {
            Gadget::disable_by(
                &*quitting,
                std::time::Instant::now() + std::time::Duration::from_secs(5),
            );
        });

        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "the idle wait of 5 s was not skipped: {:?}",
            started.elapsed()
        );
        assert!(!bridge.instance_is_some());
    }

    /// The caller of an action waits the slow time of a background call
    /// and its margin, not the call's limit, which only stops the call.
    #[test]
    fn a_lane_caller_gives_up_at_the_slow_time_and_not_at_the_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let limits = crate::wasm::runtime::limits::GuestLimits {
            long: std::time::Duration::from_secs(30),
            long_slow: std::time::Duration::from_millis(100),
            tick: std::time::Duration::from_millis(5),
            ..Default::default()
        };
        let (bridge, _collector, _causes) = cutting_bridge_under(
            tmp.path(),
            WasmRuntime::with_limits(limits).expect("runtime"),
        );
        let started = std::time::Instant::now();
        let (answered, answer) = std::sync::mpsc::channel();
        let acting = Arc::clone(&bridge);
        std::thread::spawn(move || {
            crate::best_effort::discard(
                answered.send(ErasedSearch::execute(&*acting, "loop").is_err()),
                "the test may have given up",
            );
        });

        let failed = answer
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the caller gives up long before the call's limit");

        assert!(failed, "a call that did not answer is an error");
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        bridge.disable();
    }

    /// An action whose caller stopped waiting goes on, and its answer is
    /// carried out as a background call's under the action's stamp.
    #[test]
    fn a_late_action_answer_shows_its_line_and_drops_what_needs_its_caller() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let limits = crate::wasm::runtime::limits::GuestLimits {
            long_slow: std::time::Duration::from_millis(10),
            ..Default::default()
        };
        let (bridge, collector, _causes) = cutting_bridge_under(
            tmp.path(),
            WasmRuntime::with_limits(limits).expect("runtime"),
        );
        let applied = recording_sink(&bridge);
        let stamp = crate::gadgets::UserStamp {
            value: 7,
            user_event_at: std::time::Instant::now(),
        };

        let error = ErasedSearch::execute_stamped(&*bridge, "late", Some(stamp))
            .expect_err("the caller stops waiting before the answer");

        assert_eq!(format!("{error:#}"), "the gadget is still working on it");
        let (gadget, late_stamp, effects) = applied
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the late answer is carried out");
        assert_eq!(gadget, "bounds-gadget");
        assert_eq!(late_stamp, Some(stamp));
        assert_eq!(
            effects,
            [Effect::ShowMessage("done".into()), Effect::RerunQuery]
        );
        let lane_warnings: Vec<String> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.lane" && record.level == Level::Warn)
            .map(|record| record.message.clone())
            .collect();
        assert!(
            lane_warnings
                .iter()
                .any(|message| message.starts_with("An action answered after")
                    && message
                        .ends_with("applied: show-message, rerun-query; dropped: open-settings")),
            "{lane_warnings:?}"
        );
        bridge.disable();
    }

    // ---- a direct call that runs long ----------------------

    /// A bounds-gadget bridge whose direct `search(query)` runs on a thread of
    /// its own, with the busy times scaled down to `busy` and a disable that
    /// would wait 5 s for a running call. Returns once the search has held the
    /// store for longer than `busy`, with the search's thread.
    fn bridge_behind_a_direct_search(
        tmp: &std::path::Path,
        busy: std::time::Duration,
        query: &'static str,
    ) -> (
        Arc<WasmGadgetBridge>,
        std::thread::JoinHandle<Option<GadgetResponse>>,
    ) {
        // A search limit far above the test's waits, so only a skip or a cut
        // ends the call early.
        let limits = crate::wasm::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_secs(30),
            ..Default::default()
        };
        let (bridge, _collector, _causes) =
            cutting_bridge_under(tmp, WasmRuntime::with_limits(limits).expect("runtime"));
        let bridge = Arc::new(
            Arc::try_unwrap(bridge)
                .unwrap_or_else(|_| panic!("the bridge has one owner"))
                .with_busy_times(busy)
                .with_teardown_times(
                    std::time::Duration::from_secs(5),
                    std::time::Duration::from_secs(1),
                ),
        );
        let instance = bridge.current_instance().expect("an instance");
        let running = Arc::clone(&bridge);
        let search = std::thread::spawn(move || running.search(query, None));
        let waiting_since = std::time::Instant::now();
        while instance.store.try_lock().is_ok() {
            assert!(
                !search.is_finished(),
                "the search ended without ever holding the store"
            );
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the search never took the store"
            );
            std::thread::yield_now();
        }
        let holding_since = std::time::Instant::now();
        while holding_since.elapsed() <= busy {
            std::thread::yield_now();
        }
        (bridge, search)
    }

    #[test]
    fn a_search_is_skipped_while_a_direct_search_has_run_too_long() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _looping) =
            bridge_behind_a_direct_search(tmp.path(), std::time::Duration::from_millis(50), "loop");
        let searching = Arc::clone(&bridge);

        let answer = answers_within_three_seconds(move || searching.search("grow-ok", None));

        assert!(answer.is_none(), "a skipped search gives no answer");
        bridge.disable();
    }

    /// A call that has not run long yet is waited for: the search after it
    /// answers for the query typed last.
    #[test]
    fn a_search_waits_for_a_call_that_has_not_run_long() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, sleeping) = bridge_behind_a_direct_search(
            tmp.path(),
            std::time::Duration::from_secs(10),
            "sleep-300ms",
        );
        let searching = Arc::clone(&bridge);

        answers_within_three_seconds(move || searching.search("grow-ok", None));

        assert!(
            sleeping.is_finished(),
            "the second search ran only after the first one ended"
        );
        bridge.disable();
    }

    #[test]
    fn a_disable_cuts_a_direct_call_that_ran_too_long_at_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _looping) =
            bridge_behind_a_direct_search(tmp.path(), std::time::Duration::from_millis(50), "loop");
        let started = std::time::Instant::now();
        let quitting = Arc::clone(&bridge);

        answers_within_three_seconds(move || {
            Gadget::disable_by(
                &*quitting,
                std::time::Instant::now() + std::time::Duration::from_secs(5),
            );
        });

        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "the idle wait of 5 s was not skipped: {:?}",
            started.elapsed()
        );
        assert!(!bridge.instance_is_some());
    }

    /// What reaches the gadget's effect sink, read by a test.
    fn recording_sink(bridge: &WasmGadgetBridge) -> std::sync::mpsc::Receiver<Applied> {
        let (sender, applied) = std::sync::mpsc::channel();
        Gadget::set_effect_sink(bridge, Arc::new(RecordingSink(Mutex::new(sender))));
        applied
    }

    /// The gadget asks the host to search `gadget` again, as `rerun-query`
    /// does.
    fn assert_refresh_asked(applied: &std::sync::mpsc::Receiver<Applied>, gadget: &str) {
        let (asking, stamp, effects) = applied
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the gadget is searched again");
        assert_eq!(asking, gadget);
        assert_eq!(stamp, None);
        assert_eq!(effects, [Effect::RerunQuery]);
    }

    #[test]
    fn a_skipped_search_is_asked_again_when_the_call_ends() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, sleeping) = bridge_behind_a_direct_search(
            tmp.path(),
            std::time::Duration::from_millis(50),
            "sleep-300ms",
        );
        let applied = recording_sink(&bridge);

        assert!(bridge.search("grow-ok", None).is_none(), "skipped");
        sleeping.join().expect("the first search ends");

        assert_refresh_asked(&applied, "bounds-gadget");
        assert!(applied.try_recv().is_err(), "asked once");
        bridge.disable();
    }

    #[test]
    fn a_call_without_a_skipped_search_asks_for_no_refresh() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
        let applied = recording_sink(&bridge);

        bridge.search("sleep-300ms", None);

        assert!(applied.try_recv().is_err());
        bridge.disable();
    }

    /// A search skipped while the call that made it busy was ending has
    /// missed that call's end: the skip asks for the search itself.
    #[test]
    fn a_search_owed_after_the_call_ended_is_asked_at_once_and_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
        let applied = recording_sink(&bridge);

        bridge.slot.owe_search(|| false);

        assert_refresh_asked(&applied, "bounds-gadget");
        bridge.slot.pay_owed_search();
        assert!(
            applied.try_recv().is_err(),
            "the end that comes after pays nothing more"
        );
        bridge.disable();
    }

    #[test]
    fn a_search_owed_while_the_call_runs_is_asked_when_it_ends() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
        let applied = recording_sink(&bridge);

        bridge.slot.owe_search(|| true);
        assert!(applied.try_recv().is_err(), "the call still runs");
        bridge.slot.pay_owed_search();

        assert_refresh_asked(&applied, "bounds-gadget");
        bridge.disable();
    }

    #[test]
    fn a_search_skipped_during_the_start_is_asked_again_once_started() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        bridge.disable();
        let applied = recording_sink(&bridge);
        *bridge.before_instance.lock().expect("not poisoned") = Some(Box::new(|bridge| {
            assert!(bridge.search("anything", None).is_none());
        }));

        Gadget::enable(&bridge).expect("enables");

        assert_refresh_asked(&applied, "catalog-gadget");
        bridge.disable();
    }

    /// A start holds the instance slot while it compiles and instantiates
    /// the component, which runs guest code under the long call limit. A
    /// search in that window answers at once instead of waiting for it.
    #[test]
    fn a_search_of_a_starting_gadget_answers_at_once() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = catalog_bridge(tmp.path());
        bridge.disable();
        let (entered, building) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let released = Mutex::new(released);
        *bridge.slot.instantiating.lock().expect("not poisoned") = Some(Box::new(move || {
            crate::best_effort::discard(entered.send(()), "the test may have stopped listening");
            crate::best_effort::discard(
                released.lock().expect("not poisoned").recv(),
                "a test that failed drops the release",
            );
        }));
        let bridge = Arc::new(bridge);
        let starting = Arc::clone(&bridge);
        let start = std::thread::spawn(move || Gadget::enable(&*starting));
        building
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the start builds an instance");
        let searching = Arc::clone(&bridge);

        let answer = answers_within_three_seconds(move || searching.search("anything", None));

        assert!(answer.is_none(), "a starting gadget gives no answer");
        release.send(()).expect("the start waits");
        start
            .join()
            .expect("the start does not panic")
            .expect("enables");
        bridge.disable();
    }

    #[test]
    fn abort_calls_cuts_a_call_that_runs_and_leaves_the_instance_in_place() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = bridge_behind_a_busy_lane(tmp.path(), std::time::Duration::from_millis(50));
        let instance = bridge.current_instance().expect("an instance");

        Gadget::abort_calls(&*bridge);

        assert!(instance.is_aborted(), "the running call is cut");
        assert!(
            bridge.instance_is_some(),
            "the disable that follows still takes the instance"
        );
        bridge.disable();
    }

    #[test]
    fn abort_calls_leaves_an_idle_gadget_alone_so_its_disable_still_runs() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
        let instance = bridge.current_instance().expect("an instance");

        Gadget::abort_calls(&*bridge);

        assert!(
            !instance.is_aborted(),
            "an abort flag would cut the guest's disable() as well"
        );
    }

    #[test]
    fn abort_calls_on_a_disabled_gadget_does_nothing() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector, _causes) = cutting_bridge(tmp.path());
        bridge.disable();

        Gadget::abort_calls(&*bridge);

        assert!(!bridge.instance_is_some());
    }

    /// The start-looping fixture, its `enable()` running on its own thread
    /// once the guest computes. Returns the bridge and what `enable()`
    /// answers when it ends.
    fn bridge_whose_start_loops(
        tmp: &std::path::Path,
    ) -> (
        Arc<WasmGadgetBridge>,
        std::sync::mpsc::Receiver<anyhow::Result<()>>,
    ) {
        let bridge = Arc::new(test_bridge("loop-at-enable", tmp).expect("bridge"));
        let (sender, answer) = std::sync::mpsc::channel();
        let starting = Arc::clone(&bridge);
        std::thread::spawn(move || {
            crate::best_effort::discard(
                sender.send(Gadget::enable(&*starting)),
                "the test gave up waiting and dropped the receiver",
            );
        });
        let waiting_since = std::time::Instant::now();
        loop {
            let guest_runs = bridge
                .current_instance()
                .is_some_and(|instance| !instance.wait_no_calls(std::time::Duration::ZERO));
            if guest_runs {
                break;
            }
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the guest never began its start"
            );
            std::thread::yield_now();
        }
        (bridge, answer)
    }

    /// Expects the start to end in an error within three seconds, far
    /// short of the time limit, with the instance and the lane gone.
    fn assert_start_was_cut(
        bridge: &WasmGadgetBridge,
        answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
    ) {
        let started = answer
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("the start ran on to its time limit");
        assert!(started.is_err(), "a cut start does not enable the gadget");
        assert_start_undone(bridge);
    }

    #[test]
    fn a_switch_that_goes_off_while_the_gadget_starts_cuts_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, answer) = bridge_whose_start_loops(tmp.path());

        Gadget::abort_start(&*bridge);

        assert_start_was_cut(&bridge, &answer);
    }

    #[test]
    fn a_quit_cuts_a_start_that_still_runs() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, answer) = bridge_whose_start_loops(tmp.path());

        Gadget::begin_shutdown(&*bridge);

        assert_start_was_cut(&bridge, &answer);
    }

    #[test]
    fn a_switch_that_goes_off_before_the_instance_exists_still_cuts_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
        *bridge.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

        let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

        assert!(
            format!("{error:#}").contains("turned off while it started"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
    }

    /// A minimal gadget whose start runs `at_the_end` after its last guest
    /// call, and its records.
    fn bridge_whose_start_ends_with(
        tmp: &std::path::Path,
        at_the_end: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp);
        *bridge.after_start.lock().expect("not poisoned") = Some(Box::new(at_the_end));
        (bridge, collector)
    }

    #[test]
    fn a_cut_after_the_starts_last_guest_call_undoes_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), Gadget::abort_start);

        let error = Gadget::enable(&bridge).expect_err("the start was cut");

        assert!(
            format!("{error:#}").contains("turned off while it started"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
        assert_eq!(
            guest_disables(&collector),
            0,
            "the cut stopped the store, so the guest's disable cannot run"
        );
    }

    /// A cut that stopped the instance while the guest's `start` ran ends
    /// the start before the gadget describes itself.
    #[test]
    fn a_cut_during_the_guests_start_ends_the_start_before_the_describe() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
        *bridge.after_guest_start.lock().expect("not poisoned") =
            Some(Box::new(Gadget::abort_start));

        let error = Gadget::enable(&bridge).expect_err("the start was cut");

        assert!(
            format!("{error:#}").contains("turned off while it started"),
            "{error:#}"
        );
        let describes = collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.describe")
            .count();
        assert_eq!(describes, 0, "the gadget described itself after the cut");
        assert_start_undone(&bridge);
        assert_eq!(guest_disables(&collector), 0);
    }

    #[test]
    fn a_gadget_whose_start_was_cut_late_starts_on_a_new_instance() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let cut: Arc<Mutex<Option<Arc<WasmGadgetInstance>>>> = Arc::default();
        let kept = Arc::clone(&cut);
        let (bridge, _collector) = bridge_whose_start_ends_with(tmp.path(), move |bridge| {
            *kept.lock().expect("not poisoned") = bridge.current_instance();
            Gadget::abort_start(bridge);
        });
        crate::best_effort::discard(
            Gadget::enable(&bridge),
            "the next start is what the test looks at",
        );
        *bridge.after_start.lock().expect("not poisoned") = None;

        Gadget::enable(&bridge).expect("the next start runs");

        let cut = cut
            .lock()
            .expect("not poisoned")
            .clone()
            .expect("the first start had an instance");
        let running = bridge.current_instance().expect("the gadget runs");
        assert!(
            !Arc::ptr_eq(&running, &cut),
            "the gadget runs on the instance the cut stopped"
        );
        assert!(!running.is_aborted());
        bridge.disable();
    }

    #[test]
    fn a_late_cut_after_the_instance_already_left_answers_the_error_without_an_undo() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = bridge_whose_start_ends_with(tmp.path(), |bridge| {
            // A crash or a disable took the instance first.
            drop(bridge.take_instance());
            Gadget::abort_start(bridge);
        });

        let error = Gadget::enable(&bridge).expect_err("the start was cut");

        assert!(
            format!("{error:#}").contains("turned off while it started"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
        assert_eq!(guest_disables(&collector), 0);
    }

    #[test]
    fn a_gadget_that_is_not_starting_ignores_an_abort() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = enabled_bridge("minimal-gadget", tmp.path());

        Gadget::abort_start(&bridge);
        Gadget::disable(&bridge);
        Gadget::enable(&bridge).expect("an abort of no start leaves the next one alone");

        assert!(bridge.instance_is_some());
    }

    // ---- calls that find no instance -------------------------

    /// The level and text of every `gadget.bridge` record of `collector`.
    fn bridge_records(collector: &crate::console::Collector) -> Vec<(Level, String)> {
        collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.bridge")
            .map(|record| (record.level, record.message.clone()))
            .collect()
    }

    /// A minimal gadget whose start runs `during_start` before its instance
    /// exists, the window in which the database opens, and its records.
    fn records_of_a_start_that_runs(
        during_start: impl Fn(&WasmGadgetBridge) + Send + Sync + 'static,
    ) -> Vec<(Level, String)> {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
        *bridge.before_instance.lock().expect("not poisoned") = Some(Box::new(during_start));
        Gadget::enable(&bridge).expect("enables");
        bridge.disable();
        bridge_records(&collector)
    }

    #[test]
    fn a_search_dispatched_while_the_gadget_starts_writes_nothing() {
        let records = records_of_a_start_that_runs(|bridge| {
            assert!(ErasedSearch::search(bridge, "x", None).is_none());
        });
        assert_eq!(records, []);
    }

    #[test]
    fn a_stats_call_dispatched_while_the_gadget_starts_writes_a_debug_record() {
        let records = records_of_a_start_that_runs(|bridge| {
            assert!(Gadget::stats(bridge, "item").is_err());
        });
        assert_eq!(
            records,
            [(
                Level::Debug,
                "stats() dispatched while the gadget starts".to_owned()
            )]
        );
    }

    /// A gadget whose `enable()` failed, and its records.
    fn failed_start() -> (WasmGadgetBridge, crate::console::Collector) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("failing-enable-gadget", tmp.path());
        Gadget::enable(&bridge).expect_err("the fixture's enable fails");
        (bridge, collector)
    }

    #[test]
    fn a_search_after_a_failed_start_writes_nothing() {
        let (bridge, collector) = failed_start();
        assert!(ErasedSearch::search(&bridge, "x", None).is_none());
        assert_eq!(bridge_records(&collector), []);
    }

    #[test]
    fn a_stats_call_after_a_failed_start_writes_a_debug_record() {
        let (bridge, collector) = failed_start();
        assert!(Gadget::stats(&bridge, "item").is_err());
        assert_eq!(
            bridge_records(&collector),
            [(
                Level::Debug,
                "stats() dispatched after the gadget failed to start".to_owned()
            )]
        );
    }

    #[test]
    fn a_call_after_a_crash_writes_a_debug_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("trapping-calls-gadget", tmp.path());
        Gadget::enable(&bridge).expect("the fixture enables");
        assert!(ErasedSearch::search(&bridge, "trap", None).is_none());

        assert!(Gadget::stats(&bridge, "item").is_err());

        assert_eq!(
            bridge_records(&collector),
            [(
                Level::Debug,
                "stats() dispatched on a crashed gadget".to_owned()
            )]
        );
    }

    #[test]
    fn a_search_of_a_gadget_that_was_never_started_writes_the_bug_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());

        assert!(ErasedSearch::search(&bridge, "x", None).is_none());

        assert_eq!(
            bridge_records(&collector),
            [(
                Level::Error,
                "bug: search() dispatched on disabled gadget".to_owned()
            )]
        );
    }

    #[test]
    fn beginning_the_shutdown_closes_the_lane_and_a_disable_still_ends_the_rest() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _receiver) = async_bridge(tmp.path());
        let lane = bridge.lane().expect("an enabled gadget has a lane");

        Gadget::begin_shutdown(&bridge);
        assert!(lane.is_closed());

        Gadget::disable_by(
            &bridge,
            std::time::Instant::now() + std::time::Duration::from_secs(3),
        );
        assert!(!bridge.instance_is_some());
        assert!(bridge.lane().is_none());
    }

    #[test]
    fn a_loop_in_search_turns_the_gadget_off_and_names_the_time_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = looping_bridge(tmp.path());

        let looping = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || {
            assert!(looping.search("loop", None).is_none());
        });

        assert!(!bridge.instance_is_some(), "the instance is dropped");
        let causes = causes.lock().expect("not poisoned");
        assert_eq!(causes.len(), 1, "the host hears of the crash once");
        assert_eq!(
            causes[0],
            "call the gadget's query.answer(): ran longer than its time limit of 100 ms"
        );
    }

    /// A user's disable that waits for the mutex behind a looping call
    /// returns once the deadline has stopped the loop. It took the instance
    /// out of the slot first, so the stopped call is not the crash and the
    /// host is not told of one; the guest's `disable()` meets the poisoned
    /// store.
    #[test]
    fn a_disable_behind_a_loop_returns_and_the_stopped_call_is_not_a_crash() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = looping_bridge(tmp.path());
        let instance = bridge.current_instance().expect("an instance");

        let looping = Arc::clone(&bridge);
        let search = std::thread::spawn(move || looping.search("loop", None));
        // The loop holds the store mutex from its first instruction on.
        let waiting_since = std::time::Instant::now();
        while instance.store.try_lock().is_ok() {
            assert!(
                !search.is_finished(),
                "the search ended without ever holding the store"
            );
            assert!(
                waiting_since.elapsed() < std::time::Duration::from_secs(10),
                "the search never took the store"
            );
            std::thread::yield_now();
        }
        let disabling = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || disabling.disable());

        assert!(search.join().expect("search thread ends").is_none());
        assert!(!bridge.instance_is_some(), "the instance is gone");
        assert!(
            causes.lock().expect("not poisoned").is_empty(),
            "a user's disable is not a crash"
        );
    }

    #[test]
    fn a_disable_after_the_stopped_loop_finds_nothing_to_do() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = looping_bridge(tmp.path());
        let looping = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || {
            assert!(looping.search("loop", None).is_none());
        });

        let disabling = Arc::clone(&bridge);
        finishes_within_ten_seconds(move || disabling.disable());

        assert_eq!(causes.lock().expect("not poisoned").len(), 1);
    }

    #[test]
    fn an_error_the_gadget_returns_is_no_crash() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());

        bridge
            .handle_shortcut("anything")
            .expect_err("the fixture answers every press with an error");

        assert!(bridge.instance_is_some());
        assert!(causes.lock().expect("not poisoned").is_empty());
    }

    #[test]
    fn a_call_after_the_crash_neither_runs_nor_reports_again() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());
        assert!(bridge.search("trap", None).is_none());

        assert!(bridge.search("again", None).is_none());
        bridge.execute("again").expect_err("no instance is left");

        assert_eq!(causes.lock().expect("not poisoned").len(), 1);
    }

    #[test]
    fn a_gadget_enables_again_with_a_fresh_instance_after_a_crash() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());
        assert!(bridge.search("trap", None).is_none());

        bridge.enable().expect("the gadget enables again");

        let instance = bridge.current_instance().expect("a new instance");
        let count = instance
            .probe("count", "{}")
            .expect("the new instance is enterable")
            .expect("the gadget answers");
        assert_eq!(count, "1", "the new instance counts its own enables");
        assert_eq!(causes.lock().expect("not poisoned").len(), 1);
    }

    #[test]
    fn a_search_that_waits_behind_a_trapping_enable_leaves_the_failure_to_enable() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("trapping-calls-gadget", tmp.path()).expect("bridge");
        let causes = Causes::default();
        let sink = Arc::clone(&causes);
        bridge.set_crash_hook(Arc::new(move |cause| {
            sink.lock().expect("not poisoned").push(cause);
            true
        }));
        // `enable()` stores the instance before the guest's `enable()` runs.
        // The guest traps there, which poisons the store, and a search that
        // waited for the store then enters the poisoned instance.
        let instance = bridge.ensure_instance().expect("instantiate");
        instance
            .update(&[act("trap")])
            .expect_err("the guest traps");

        assert!(bridge.search("anything", None).is_none());

        assert!(
            causes.lock().expect("not poisoned").is_empty(),
            "the failed enable owns the failure, not the search that came after it"
        );
        assert!(
            bridge.instance_is_some(),
            "enable() takes the instance down itself"
        );
    }

    #[test]
    fn a_re_enable_between_the_teardown_and_the_hook_keeps_its_scheduler() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = Arc::new(test_bridge("trapping-calls-gadget", tmp.path()).expect("bridge"));
        let in_hook = Arc::downgrade(&bridge);
        bridge.set_crash_hook(Arc::new(move |_cause| {
            if let Some(bridge) = in_hook.upgrade() {
                bridge.enable().expect("the gadget enables again");
            }
            true
        }));
        bridge.enable().expect("the fixture enables");

        assert!(bridge.search("trap", None).is_none());

        assert!(
            bridge
                .slot
                .scheduler_handle
                .lock()
                .expect("not poisoned")
                .is_some(),
            "the scheduler of the new instance runs"
        );
        assert!(!bridge.slot.scheduler_shutdown.load(Ordering::Relaxed));
    }

    #[test]
    fn a_crash_the_host_declines_is_written_without_saying_it_was_turned_off() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");
        bridge.set_crash_hook(Arc::new(|_cause| false));
        bridge.enable().expect("the fixture enables");

        assert!(bridge.search("trap", None).is_none());

        let record = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.crash")
            .expect("the crash is written");
        assert_eq!(record.message, "Trapping-Calls Test Gadget crashed");
    }

    #[test]
    fn a_crash_writes_one_record_with_the_cause_and_the_backtrace() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");
        bridge.set_crash_hook(Arc::new(|_cause| true));
        bridge.enable().expect("the fixture enables");

        assert!(bridge.search("trap", None).is_none());

        let crashes: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.crash")
            .collect();
        assert_eq!(crashes.len(), 1, "one crash record");
        let record = &crashes[0];
        assert_eq!(record.level, Level::Error);
        assert_eq!(
            record.message,
            "Trapping-Calls Test Gadget crashed and was turned off"
        );
        let field = |name: &str| {
            record
                .fields
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string())
                .unwrap_or_else(|| panic!("the record has the field {name}"))
        };
        assert!(
            field("cause").contains("call the gadget's query.answer(): wasm trap"),
            "{}",
            field("cause")
        );
        assert!(
            field("trap").contains("wasm backtrace"),
            "{}",
            field("trap")
        );
    }

    #[test]
    fn a_scheduled_task_that_traps_turns_the_gadget_off_and_ends_the_scheduler() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());
        let lane = bridge.lane().expect("enabled");

        // The fire is queued: the scheduler does not wait for the guest.
        let flow = fire_task(&bridge.slot, "trap");
        assert!(flow.is_continue());
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        assert!(!bridge.instance_is_some());
        assert_eq!(causes.lock().expect("not poisoned").len(), 1);
        assert!(
            bridge.slot.scheduler_shutdown.load(Ordering::Relaxed),
            "the crash stops the scheduler"
        );
    }

    #[test]
    fn a_scheduled_task_that_runs_keeps_the_scheduler_going() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());
        let lane = bridge.lane().expect("enabled");

        let flow = fire_task(&bridge.slot, "some-other-task");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));

        assert!(flow.is_continue());
        assert!(bridge.instance_is_some());
        assert!(causes.lock().expect("not poisoned").is_empty());
    }

    #[test]
    fn a_fire_on_a_gadget_without_a_lane_ends_the_scheduler() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _causes) = crashing_bridge(tmp.path());
        Gadget::disable(&bridge);

        assert!(fire_task(&bridge.slot, "some-other-task").is_break());
    }

    #[test]
    fn a_due_task_reaches_the_gadget_as_an_event_and_writes_its_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = async_bridge_in(tmp.path(), context).0;

        assert!(fire_task(&bridge.slot, "cleanup").is_continue());

        assert_eq!(log_after_idle(&bridge), vec!["scheduled cleanup"]);
        let record = collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.task")
            .expect("the task writes its record");
        assert_eq!(record.level, Level::Info);
        assert_eq!(record.message, "async-gadget ran task \"cleanup\"");
    }

    #[test]
    fn a_crash_releases_what_the_host_gave_the_instance() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _causes) = crashing_bridge(tmp.path());
        let instance = bridge.current_instance().expect("enabled");
        assert!(instance.with_state_mut(|state| state.gadget_source.is_some()));

        assert!(bridge.search("trap", None).is_none());

        assert!(
            instance.with_state_mut(|state| state.gadget_source.is_none()),
            "clear_caps ran on the crashed instance"
        );
    }

    #[test]
    fn a_stale_instance_cannot_tear_down_its_successor() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, causes) = crashing_bridge(tmp.path());
        let old = bridge.current_instance().expect("enabled");
        assert!(bridge.search("trap", None).is_none());
        bridge.enable().expect("the gadget enables again");
        let fresh = bridge.current_instance().expect("a new instance");
        let error = old
            .update(&[act("again")])
            .expect_err("the old store is poisoned");

        assert!(!bridge.slot.quarantine(&old, &error));
        let reported: anyhow::Result<()> = bridge.guest_result(&old, Err(error));

        assert!(reported.is_err(), "the caller still sees the error");
        let stored = bridge.current_instance().expect("the new instance stays");
        assert!(Arc::ptr_eq(&stored, &fresh));
        assert_eq!(causes.lock().expect("not poisoned").len(), 1);
        assert!(
            bridge
                .slot
                .scheduler_handle
                .lock()
                .expect("not poisoned")
                .is_some(),
            "the new instance keeps its scheduler"
        );
        assert!(!bridge.slot.scheduler_shutdown.load(Ordering::Relaxed));
    }

    #[test]
    fn a_crash_during_enable_leaves_no_scheduler_on_the_dead_instance() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("trapping-calls-gadget", tmp.path()).expect("bridge");
        // The instance is stored before the guest's enable() runs, so a
        // call that was waiting for it can crash it first.
        let instance = bridge.ensure_instance().expect("instantiate");
        assert!(bridge.search("trap", None).is_none());

        bridge.spawn_scheduler(instance);

        assert!(
            bridge
                .slot
                .scheduler_handle
                .lock()
                .expect("not poisoned")
                .is_none(),
            "no scheduler keeps the poisoned store alive"
        );
    }

    #[test]
    fn a_crash_and_a_disable_at_once_tear_down_at_most_once() {
        for _ in 0..50 {
            let tmp = tempfile::tempdir().expect("tempdir");
            let (bridge, causes) = crashing_bridge(tmp.path());

            std::thread::scope(|scope| {
                scope.spawn(|| {
                    assert!(bridge.search("trap", None).is_none());
                });
                scope.spawn(|| bridge.disable());
            });

            assert!(!bridge.instance_is_some());
            let heard = causes.lock().expect("not poisoned").len();
            assert!(heard <= 1, "the host heard of the crash {heard} times");
        }
    }

    #[test]
    fn calls_that_find_the_slot_empty_after_a_crash_are_no_bug() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("trapping-calls-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp.path(),
            test_caps(),
        )
        .expect("bridge");
        bridge.enable().expect("the fixture enables");
        assert!(bridge.search("trap", None).is_none());

        assert!(bridge.search("again", None).is_none());

        let bridge_errors = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.bridge" && record.level == Level::Error)
            .count();
        assert_eq!(bridge_errors, 0);
    }

    #[test]
    fn instance_drop_releases_memory() {
        // After `take_instance` and every local clone are
        // dropped, the `Weak` must fail to upgrade — proof
        // that nothing is leaking the wasmtime `Store`.
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");

        let instance = bridge.ensure_instance().expect("instantiate");
        let weak = bridge.instance_weak().expect("weak snapshot");
        assert!(weak.upgrade().is_some());

        drop(instance);
        drop(bridge.take_instance().expect("take"));

        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn sql_config_applied_on_each_instance() {
        // Each fresh instance must be able to open its SQL
        // storage — proof that `ensure_instance` re-applied
        // the cached config onto the new `GadgetState`
        // (which would otherwise default to `SqlConfig::None`).
        let tmp = tempfile::tempdir().expect("tempdir");
        let gadget_dir = tmp.path().join("sql-gadget");
        std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

        let wasm_src =
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
        std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

        std::fs::write(
            gadget_dir.join("migrations/001_init.sql"),
            "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
        )
        .expect("write migration");
        std::fs::write(
            gadget_dir.join("manifest.toml"),
            r#"
[gadget]
id = "sql-gadget"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#,
        )
        .expect("write manifest");

        let app_data = tempfile::tempdir().expect("app data tempdir");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        let gadget_id = manifest.gadget.id.as_str();

        // Build caps with actual SQL storage from the source.
        let mut migration_contents = Vec::new();
        if let Some(sql_def) = manifest.storage.as_ref().and_then(|s| s.sql.as_ref()) {
            for path in &sql_def.migrations {
                let bytes = source.read_file(path).expect("read migration");
                migration_contents.push(String::from_utf8(bytes).expect("utf8"));
            }
        }
        let db_path = app_data
            .path()
            .join("gadget-home")
            .join(gadget_id)
            .join("sql")
            .join("storage.sqlite3");
        let caps = test_caps_with_sql(Some(Arc::new(crate::caps::SqlStorageCap::new(
            db_path,
            migration_contents,
            std::time::Duration::from_secs(10),
        ))));

        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data.path(),
            caps,
        )
        .expect("bridge construction");

        assert!(matches!(
            bridge.sql_config_for_tests(),
            SqlConfig::Configured { .. }
        ));

        // Two instantiations across an explicit teardown
        // exercise that the bridge retains the SQL config
        // and can build working caps for each.
        let first = bridge.ensure_instance().expect("first ensure");
        assert!(
            build_test_caps(&bridge).sql_storage.is_some(),
            "first caps should have SQL storage"
        );
        first.clear_caps();
        drop(first);
        let _ = bridge.take_instance();

        let second = bridge.ensure_instance().expect("second ensure");
        let caps = build_test_caps(&bridge);
        assert!(
            caps.sql_storage.is_some(),
            "second caps should have SQL storage"
        );
        drop(caps);
        drop(second);
    }

    #[test]
    fn manifest_without_tasks_parses_no_scheduler_entries() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge construction");
        assert!(bridge.parsed_tasks.is_empty());
    }

    // ---- a transaction an instance left open -----------

    /// The SQL transaction fixture over a database of its own in
    /// `app_data`, and the collector of its records.
    fn sql_transaction_bridge(
        app_data: &std::path::Path,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
        let migration = std::fs::read_to_string(fixture_path.join("migrations/001_init.sql"))
            .expect("read the migration");
        sql_transaction_bridge_migrating(app_data, migration, std::time::Duration::from_secs(10))
    }

    /// The SQL transaction fixture whose database at
    /// `app_data/storage.sqlite3` is brought up by `migration`, which may
    /// run for `limit`.
    fn sql_transaction_bridge_migrating(
        app_data: &std::path::Path,
        migration: String,
        limit: std::time::Duration,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        sql_transaction_bridge_on(test_runtime(), app_data, migration, limit)
    }

    /// [`sql_transaction_bridge_migrating`] on `runtime`, for a test that
    /// needs other limits for the gadget's calls.
    fn sql_transaction_bridge_on(
        runtime: Arc<WasmRuntime>,
        app_data: &std::path::Path,
        migration: String,
        limit: std::time::Duration,
    ) -> (WasmGadgetBridge, crate::console::Collector) {
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("sql-transaction-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open fixture"));
        let caps = test_caps_with_sql(Some(Arc::new(crate::caps::SqlStorageCap::new(
            app_data.join("storage.sqlite3"),
            vec![migration],
            limit,
        ))));
        let (context, collector) = LogContext::test_context_collecting();
        let bridge = WasmGadgetBridge::new(
            source.manifest().clone(),
            runtime,
            context,
            source,
            app_data,
            caps,
        )
        .expect("bridge construction");
        (bridge, collector)
    }

    /// What the running fixture answers when it begins a transaction of
    /// its own, and how many rows of `items` it sees.
    fn begin_and_count(bridge: &WasmGadgetBridge) -> (Result<String, String>, String) {
        let instance = bridge.current_instance().expect("the gadget runs");
        let began = instance
            .probe("begin", "{}")
            .expect("the call does not trap");
        let count = instance
            .probe("count", "{}")
            .expect("the call does not trap")
            .expect("the gadget counts");
        (began, count)
    }

    #[test]
    fn a_crash_rolls_back_the_transaction_its_call_left_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        bridge.enable().expect("the fixture enables");

        bridge
            .execute("open-and-trap")
            .expect_err("the call traps with its transaction open");
        assert!(!bridge.instance_is_some(), "the crash ended the instance");
        bridge.enable().expect("the gadget is turned on again");

        assert_eq!(
            begin_and_count(&bridge),
            (Ok("began".to_owned()), "0".to_owned())
        );
        bridge.disable();
    }

    #[test]
    fn a_disable_rolls_back_the_transaction_a_call_left_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        bridge.enable().expect("the fixture enables");

        bridge
            .execute("open")
            .expect("the call returns with its transaction open");
        bridge.disable();
        bridge.enable().expect("the gadget is turned on again");

        assert_eq!(
            begin_and_count(&bridge),
            (Ok("began".to_owned()), "0".to_owned())
        );
        bridge.disable();
    }

    #[test]
    fn a_failed_enable_rolls_back_the_transaction_it_left_open() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        // A first start creates the database. The flag goes in through a
        // connection of the test's own, as the gadget's connections are
        // its instances'.
        bridge.enable().expect("the fixture enables");
        bridge.disable();
        crate::storage::raw_connection(&tmp.path().join("storage.sqlite3"))
            .execute("INSERT INTO control (flag) VALUES ('fail-enable')", [])
            .expect("ask the next enable to fail");

        let error = bridge
            .enable()
            .expect_err("the enable fails with its transaction open");
        assert!(
            format!("{error:#}").contains("asked to fail with a transaction open"),
            "{error:#}"
        );
        bridge
            .enable()
            .expect("the flag was taken, so this enable runs");

        assert_eq!(
            begin_and_count(&bridge),
            (Ok("began".to_owned()), "0".to_owned())
        );
        bridge.disable();
    }

    #[test]
    fn a_rolled_back_transaction_leaves_a_warning_about_the_gadget() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = sql_transaction_bridge(tmp.path());
        bridge.enable().expect("the fixture enables");

        bridge
            .execute("open")
            .expect("the call returns with its transaction open");
        bridge.disable();

        let warnings: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.level == Level::Warn && record.target == "gadget.cap.sql")
            .map(|record| (record.gadget.clone(), record.message.clone()))
            .collect();
        assert_eq!(
            warnings,
            [(
                Some("sql-transaction-gadget".to_owned()),
                "Rolled back the SQL transaction the gadget left open".to_owned()
            )]
        );
    }

    #[test]
    fn an_instance_that_closed_its_transactions_ends_without_a_warning() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = sql_transaction_bridge(tmp.path());
        bridge.enable().expect("the fixture enables");

        assert_eq!(
            begin_and_count(&bridge),
            (Ok("began".to_owned()), "0".to_owned())
        );
        bridge.disable();

        assert!(
            !collector
                .records()
                .iter()
                .any(|record| record.target == "gadget.cap.sql"),
            "{:#?}",
            collector.records()
        );
    }

    // ---- the database opens with the instance -----------

    #[test]
    fn the_database_opens_when_the_gadget_starts_and_closes_when_it_stops() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        let database = tmp.path().join("storage.sqlite3");
        assert!(!database.exists(), "a gadget that is off opens nothing");

        bridge.enable().expect("the fixture enables");
        assert!(database.exists(), "the start opened {}", database.display());
        let instance = bridge.current_instance().expect("the gadget runs");
        assert_eq!(begin_and_count(&bridge).1, "0", "the migration ran");
        let connection = instance.with_state_mut(|state| {
            Arc::downgrade(
                state
                    .sql_storage
                    .as_ref()
                    .expect("the instance's connection"),
            )
        });
        bridge.disable();

        assert!(
            connection.upgrade().is_none(),
            "the connection outlived its instance"
        );
    }

    #[test]
    fn each_start_opens_a_connection_of_its_own() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        let connection_of = |bridge: &WasmGadgetBridge| {
            bridge
                .current_instance()
                .expect("the gadget runs")
                .with_state_mut(|state| {
                    Arc::clone(
                        state
                            .sql_storage
                            .as_ref()
                            .expect("the instance's connection"),
                    )
                })
        };

        bridge.enable().expect("the fixture enables");
        let first = connection_of(&bridge);
        bridge.disable();
        bridge.enable().expect("the fixture enables again");
        let second = connection_of(&bridge);
        bridge.disable();

        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn a_start_whose_migration_never_ends_fails_with_the_time_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = sql_transaction_bridge_migrating(
            tmp.path(),
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .to_owned(),
            std::time::Duration::from_millis(200),
        );

        let error = bridge.enable().expect_err("the migration never ends");

        let message = format!("{error:#}");
        assert!(
            message.starts_with("open the gadget's database: "),
            "{message}"
        );
        assert!(
            message.contains("ran past the call's time limit"),
            "{message}"
        );
        assert!(!bridge.instance_is_some(), "no instance was built");
        let records: Vec<_> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.enable")
            .map(|record| (record.level, record.message.clone()))
            .collect();
        assert_eq!(records, [(Level::Error, message)]);
    }

    /// The SQL transaction fixture whose one migration never ends and may
    /// run for 10 seconds, with `cut` run right before the migrations
    /// start, after the start's own look at the abort flag.
    fn bridge_whose_migrations_are_cut_by(
        app_data: &std::path::Path,
        cut: fn(&WasmGadgetBridge),
    ) -> (
        Arc<WasmGadgetBridge>,
        crate::console::Collector,
        std::sync::mpsc::Receiver<anyhow::Result<()>>,
    ) {
        let (bridge, collector) = sql_transaction_bridge_migrating(
            app_data,
            "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
             (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                .to_owned(),
            std::time::Duration::from_secs(10),
        );
        let bridge = Arc::new(bridge);
        let weak = Arc::downgrade(&bridge);
        bridge
            .slot
            .caps
            .sql_storage
            .as_ref()
            .expect("the fixture has SQL")
            .set_before_migrations(Box::new(move || {
                if let Some(bridge) = weak.upgrade() {
                    cut(&bridge);
                }
            }));
        let (sender, answer) = std::sync::mpsc::channel();
        let starting = Arc::clone(&bridge);
        std::thread::spawn(move || {
            crate::best_effort::discard(
                sender.send(Gadget::enable(&*starting)),
                "the test gave up waiting and dropped the receiver",
            );
        });
        (bridge, collector, answer)
    }

    /// Expects the start to end within three seconds, far short of the
    /// migrations' ten, as cut, with nothing left of it and no error record.
    fn assert_migrations_were_cut(
        bridge: &WasmGadgetBridge,
        collector: &crate::console::Collector,
        answer: &std::sync::mpsc::Receiver<anyhow::Result<()>>,
    ) {
        let started = answer
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("the migrations ran on to their limit");
        let error = started.expect_err("a cut start does not enable the gadget");
        assert_eq!(
            format!("{error:#}"),
            "the gadget was turned off while it started"
        );
        assert_start_undone(bridge);
        assert!(
            !collector
                .records()
                .iter()
                .any(|record| record.target == "gadget.enable" && record.level == Level::Error),
            "{:#?}",
            collector.records()
        );
    }

    #[test]
    fn a_switch_that_goes_off_while_its_migrations_run_cuts_them() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, answer) =
            bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::abort_start);

        assert_migrations_were_cut(&bridge, &collector, &answer);
    }

    #[test]
    fn a_quit_cuts_a_start_while_its_migrations_run() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, answer) =
            bridge_whose_migrations_are_cut_by(tmp.path(), Gadget::begin_shutdown);

        assert_migrations_were_cut(&bridge, &collector, &answer);
    }

    /// A start that was cut before its database opened opens none: the
    /// migrations of a gadget the user no longer wants do not run.
    #[test]
    fn a_switch_that_goes_off_before_the_database_opens_opens_none() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        *bridge.before_instance.lock().expect("not poisoned") = Some(Box::new(Gadget::abort_start));

        let error = Gadget::enable(&bridge).expect_err("the start was cut before it began");

        assert_eq!(
            format!("{error:#}"),
            "the gadget was turned off while it started"
        );
        assert!(
            !tmp.path().join("storage.sqlite3").exists(),
            "the database was opened"
        );
    }

    /// One row of a statement without a loop, so SQLite never looks at
    /// its progress handler or an interrupt while it runs: `terms` calls
    /// of about 10 ms each, `randomblob` keeping SQLite from computing one
    /// call for all of them.
    fn loop_free_statement(terms: usize) -> String {
        format!(
            "SELECT {}",
            vec!["length(upper(hex(randomblob(4000000))))"; terms].join(" + ")
        )
    }

    /// A statement that runs past its call's limit is given up when the
    /// limit and a short grace have passed, and the call ends with a trap
    /// that names the limit, whatever the statement does meanwhile. The
    /// gadget is turned off like one whose call ran past its limit.
    #[test]
    fn a_statement_past_its_call_s_limit_ends_the_call_near_the_limit() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let runtime = WasmRuntime::with_limits(crate::wasm::runtime::limits::GuestLimits {
            quick: std::time::Duration::from_millis(300),
            long: std::time::Duration::from_millis(300),
            ..Default::default()
        })
        .expect("runtime construction succeeds");
        let migration = std::fs::read_to_string(
            std::path::Path::new(FIXTURE_ROOT)
                .join("sql-transaction-gadget/migrations/001_init.sql"),
        )
        .expect("read the migration");
        let (bridge, _collector) = sql_transaction_bridge_on(
            runtime,
            tmp.path(),
            migration,
            std::time::Duration::from_secs(10),
        );
        bridge.enable().expect("the fixture enables");
        let instance = bridge.current_instance().expect("the gadget runs");
        let started = std::time::Instant::now();

        let answer =
            bridge.guest_result(&instance, instance.probe("run", &loop_free_statement(400)));

        let elapsed = started.elapsed();
        let error = answer.expect_err("the call traps");
        assert!(
            elapsed < std::time::Duration::from_millis(1500),
            "the call ended after {elapsed:?}, not near its 300 ms"
        );
        assert!(
            format!("{error:#}").contains("ran longer than its time limit of 300 ms"),
            "{error:#}"
        );
        assert!(
            !bridge.instance_is_some(),
            "the gadget whose statement was given up is turned off"
        );
    }

    /// A row of nine values of 16 MB each needs more than the 128 MiB a
    /// gadget's connection may hold, so SQLite runs out of memory building
    /// it, and the gadget is turned off like one past its memory limit.
    #[test]
    fn a_gadget_whose_statement_needs_more_than_its_memory_is_turned_off() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = sql_transaction_bridge(tmp.path());
        bridge.enable().expect("the fixture enables");
        let instance = bridge.current_instance().expect("the gadget runs");
        let wide_row = format!("SELECT {}", ["hex(zeroblob(8000000))"; 9].join(", "));

        let answer = bridge.guest_result(&instance, instance.probe("run", &wide_row));

        let error = answer.expect_err("the call traps");
        assert!(
            format!("{error:#}")
                .contains("needed more than the 128 MiB of memory its database may use"),
            "{error:#}"
        );
        assert!(
            !bridge.instance_is_some(),
            "the gadget past its memory is turned off"
        );
    }

    /// Construct a WASM bridge with a `[storage.sql]` block
    /// declared in its manifest. `source_root` is where the
    /// gadget files are written (typically a tempdir owned
    /// by the caller so the on-disk layout can be inspected
    /// before cleanup). The single migration creates a
    /// trivial `probe` table; tests do not care about the
    /// contents, only that the path is correct.
    fn bridge_with_sql(
        gadget_id: &str,
        source_root: &std::path::Path,
        app_data_dir: &std::path::Path,
    ) -> anyhow::Result<WasmGadgetBridge> {
        let gadget_dir = source_root.join(gadget_id);
        std::fs::create_dir_all(gadget_dir.join("migrations")).expect("mkdir");

        let wasm_src =
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
        std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

        std::fs::write(
            gadget_dir.join("migrations/001_init.sql"),
            "CREATE TABLE IF NOT EXISTS probe (id INTEGER PRIMARY KEY);",
        )
        .expect("write migration");
        std::fs::write(
            gadget_dir.join("manifest.toml"),
            format!(
                r#"
[gadget]
id = "{gadget_id}"
name = "SQL Gadget"
description = "gadget with sql config"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:circle-stack"

[storage.sql]
migrations = ["migrations/001_init.sql"]
"#
            ),
        )
        .expect("write manifest");

        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data_dir,
            test_caps(),
        )
    }

    /// The host-managed storage path must follow the
    /// `gadget-home/<id>/sql/storage.sqlite3` layout.
    /// This is a structural guarantee for both gadget
    /// authors (who reason about where their data lives)
    /// and the uninstall flow (which deletes the
    /// `gadget-home/<id>/` subtree to clean up).
    #[test]
    fn sql_config_uses_gadget_home_layout() {
        let source_root = tempfile::tempdir().expect("source tempdir");
        let app_data = tempfile::tempdir().expect("app data tempdir");
        let bridge =
            bridge_with_sql("layout-gadget", source_root.path(), app_data.path()).expect("bridge");

        match bridge.sql_config_for_tests() {
            SqlConfig::Configured { db_path, .. } => {
                let expected = app_data
                    .path()
                    .join("gadget-home")
                    .join("layout-gadget")
                    .join("sql")
                    .join("storage.sqlite3");
                assert_eq!(db_path, &expected);
            }
            SqlConfig::None => panic!("expected SqlConfig::Configured"),
        }
    }

    /// Gadget IDs that share a textual prefix (e.g. `foo` vs
    /// `foo-bar`) must land in separate directories. A bug
    /// that used the ID as a flat filename prefix instead of
    /// a directory segment would let `foo-bar` stomp on
    /// `foo`'s storage.
    #[test]
    fn sql_config_path_isolated_by_gadget_id() {
        let short_root = tempfile::tempdir().expect("short source tempdir");
        let long_root = tempfile::tempdir().expect("long source tempdir");
        let app_data = tempfile::tempdir().expect("app data tempdir");
        let short =
            bridge_with_sql("foo", short_root.path(), app_data.path()).expect("short bridge");
        let long =
            bridge_with_sql("foo-bar", long_root.path(), app_data.path()).expect("long bridge");

        let (
            SqlConfig::Configured { db_path: short, .. },
            SqlConfig::Configured { db_path: long, .. },
        ) = (short.sql_config_for_tests(), long.sql_config_for_tests())
        else {
            panic!("both bridges must have SqlConfig::Configured");
        };

        assert_ne!(short, long);
        // Directory containment also differs — the `foo`
        // tree must not contain anything from `foo-bar`.
        let short_root = short.parent().and_then(|p| p.parent()).expect("foo root");
        let long_root = long
            .parent()
            .and_then(|p| p.parent())
            .expect("foo-bar root");
        assert_ne!(short_root, long_root);
    }

    /// A gadget with no `[storage.sql]` block must not cause
    /// any `gadget-home/` directory to be created: the bridge
    /// constructor is a no-op for storage in that case.
    #[test]
    fn no_sql_config_creates_no_directory() {
        let app_data = tempfile::tempdir().expect("app data tempdir");
        let _bridge = test_bridge("minimal-gadget", app_data.path()).expect("bridge construction");

        let gadget_home = app_data.path().join("gadget-home");
        assert!(
            !gadget_home.exists(),
            "gadget-home/ must not be created for a gadget without [storage.sql]"
        );
    }

    #[test]
    fn parses_task_schedules_when_present() {
        // Tempdir manifest because no committed fixture
        // declares two `[schedules]`.
        let tmp = tempfile::tempdir().expect("tempdir");
        let gadget_dir = tmp.path().join("task-gadget");
        std::fs::create_dir_all(&gadget_dir).expect("mkdir");

        let wasm_src =
            std::path::Path::new(FIXTURE_ROOT).join("minimal-gadget/minimal_gadget.wasm");
        std::fs::copy(&wasm_src, gadget_dir.join("minimal_gadget.wasm")).expect("copy wasm");

        std::fs::write(
            gadget_dir.join("manifest.toml"),
            r#"
[gadget]
id = "task-gadget"
name = "Task Gadget"
description = "gadget with scheduled tasks"
version = "0.0.0"
wasm = "minimal_gadget.wasm"
icon = "heroicons:clock"

[schedules.hourly]
cron = "0 * * * *"

[schedules.every-five]
cron = "*/5 * * * *"
"#,
        )
        .expect("write manifest");

        let app_data = tempfile::tempdir().expect("tempdir");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&gadget_dir).expect("open directory"));
        let manifest = source.manifest().clone();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            app_data.path(),
            test_caps(),
        )
        .expect("bridge construction");

        assert_eq!(bridge.parsed_tasks.len(), 2);
        // The schedules are a table, so they come in the order of their ids.
        assert_eq!(bridge.parsed_tasks[0].id, "every-five");
        assert_eq!(bridge.parsed_tasks[1].id, "hourly");
    }

    // ---- records while the migrations run ------------------

    /// Timers a test fires by hand, oldest first.
    #[derive(Default)]
    struct HandTimers {
        jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
    }

    impl super::super::runtime::lane::Timers for HandTimers {
        fn after(
            &self,
            _delay: std::time::Duration,
            job: Box<dyn FnOnce() + Send>,
        ) -> super::super::runtime::lane::TimerCancel {
            self.jobs.lock().expect("not poisoned").push(job);
            super::super::runtime::lane::TimerCancel::none()
        }
    }

    impl HandTimers {
        /// Fires the oldest armed timer. `false` when none is armed.
        fn fire(&self) -> bool {
            let job = {
                let mut jobs = self.jobs.lock().expect("not poisoned");
                if jobs.is_empty() {
                    return false;
                }
                jobs.remove(0)
            };
            job();
            true
        }
    }

    /// A gadget whose database runs `migrations` within `limit` on its start,
    /// and whose migration records run on hand timers. `during` runs right
    /// before the migrations, with the timers and the start's cut flag.
    fn migrating_bridge(
        tmp: &std::path::Path,
        migrations: Vec<String>,
        limit: std::time::Duration,
        during: impl FnOnce(&HandTimers, &AtomicBool) + Send + 'static,
    ) -> (WasmGadgetBridge, crate::console::Collector, Arc<HandTimers>) {
        let storage = Arc::new(crate::caps::SqlStorageCap::new(
            tmp.join("storage.sqlite3"),
            migrations,
            limit,
        ));
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let (context, collector) = LogContext::test_context_collecting();
        let timers = Arc::new(HandTimers::default());
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            context,
            source,
            tmp,
            test_caps_with_sql(Some(Arc::clone(&storage))),
        )
        .expect("bridge construction")
        .with_migration_timers(Arc::clone(&timers) as _);
        let hand = Arc::clone(&timers);
        let cut = Arc::clone(&bridge.slot.abort_requested);
        storage.set_before_migrations(Box::new(move || during(&hand, &cut)));
        (bridge, collector, timers)
    }

    /// The records of the database's open, as level and message.
    fn migration_records(collector: &crate::console::Collector) -> Vec<(Level, String)> {
        collector
            .records()
            .into_iter()
            .filter(|record| {
                record.target == "gadget.cap.sql"
                    && (record.message.contains("migrations")
                        || record.message.contains("database"))
            })
            .map(|record| (record.level, record.message.clone()))
            .collect()
    }

    fn one_table() -> Vec<String> {
        vec!["CREATE TABLE notes (text TEXT);".to_owned()]
    }

    #[test]
    fn migrations_that_run_long_write_a_record_and_one_when_the_database_opened() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, _timers) = migrating_bridge(
            tmp.path(),
            one_table(),
            std::time::Duration::from_secs(10),
            |timers, _cut| assert!(timers.fire(), "a record is armed"),
        );

        Gadget::enable(&bridge).expect("enables");

        let records = migration_records(&collector);
        assert_eq!(records.len(), 2, "{records:?}");
        assert_eq!(records[0].0, Level::Info);
        assert!(
            records[0].1.contains("migrations have run for"),
            "{records:?}"
        );
        assert_eq!(records[1].0, Level::Info);
        assert!(records[1].1.contains("opened after"), "{records:?}");
        bridge.disable();
    }

    #[test]
    fn migrations_that_run_on_write_a_record_each_time_and_one_at_the_end() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, _timers) = migrating_bridge(
            tmp.path(),
            one_table(),
            std::time::Duration::from_secs(10),
            |timers, _cut| {
                assert!(timers.fire(), "the first record is armed");
                assert!(timers.fire(), "the first record armed the next");
            },
        );

        Gadget::enable(&bridge).expect("enables");

        let messages: Vec<String> = migration_records(&collector)
            .into_iter()
            .map(|(_, message)| message)
            .collect();
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert!(messages[2].contains("opened after"), "{messages:?}");
        bridge.disable();
    }

    #[test]
    fn migrations_that_end_in_time_write_no_record_even_when_a_timer_fires_late() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, timers) = migrating_bridge(
            tmp.path(),
            one_table(),
            std::time::Duration::from_secs(10),
            |_timers, _cut| {},
        );

        Gadget::enable(&bridge).expect("enables");
        assert!(timers.fire(), "the first record stayed armed");

        assert_eq!(migration_records(&collector), []);
        bridge.disable();
    }

    #[test]
    fn migrations_cut_by_a_turn_off_close_with_an_info_record() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, _timers) = migrating_bridge(
            tmp.path(),
            one_table(),
            std::time::Duration::from_secs(10),
            |timers, cut| {
                assert!(timers.fire(), "a record is armed");
                cut.store(true, Ordering::SeqCst);
            },
        );

        Gadget::enable(&bridge).expect_err("the start was cut");

        let records = migration_records(&collector);
        assert_eq!(records.len(), 2, "{records:?}");
        assert_eq!(records[1].0, Level::Info);
        assert!(
            records[1].1.contains("Stopped the migrations"),
            "{records:?}"
        );
    }

    /// An open that unwinds ends its records too: the armed timer may not
    /// write "still running" records for an open that is gone.
    #[test]
    fn migrations_that_panic_leave_no_record_armed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, timers) = migrating_bridge(
            tmp.path(),
            one_table(),
            std::time::Duration::from_secs(10),
            |timers, _cut| {
                assert!(timers.fire(), "a record is armed");
                panic!("the open fails in host code");
            },
        );

        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            crate::panics::recovering(|| Gadget::enable(&bridge))
        }));
        assert!(unwound.is_err(), "the open unwound");
        let before = migration_records(&collector).len();
        timers.fire();

        assert_eq!(
            migration_records(&collector).len(),
            before,
            "no record after the open is gone"
        );
    }

    #[test]
    fn migrations_past_their_limit_close_with_a_warning() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector, _timers) = migrating_bridge(
            tmp.path(),
            vec![
                "CREATE TABLE endless AS WITH RECURSIVE c(x) AS \
                 (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) AS n FROM c;"
                    .to_owned(),
            ],
            std::time::Duration::from_millis(200),
            |timers, _cut| assert!(timers.fire(), "a record is armed"),
        );

        Gadget::enable(&bridge).expect_err("the migration never ends");

        let records = migration_records(&collector);
        let closing = records.last().expect("a closing record");
        assert_eq!(closing.0, Level::Warn, "{records:?}");
        assert!(closing.1.contains("failed after"), "{records:?}");
    }

    /// The bounds fixture under `limits`, enabled, whose host notes go to
    /// the returned notes.
    fn noted_bridge(
        tmp: &std::path::Path,
        limits: crate::wasm::runtime::limits::GuestLimits,
    ) -> (
        Arc<WasmGadgetBridge>,
        Arc<crate::gadget_status::ProblemNotes>,
    ) {
        let (bridge, collector, _causes) =
            cutting_bridge_under(tmp, WasmRuntime::with_limits(limits).expect("runtime"));
        let notes = Arc::new(crate::gadget_status::ProblemNotes::default());
        Gadget::set_host_notes(
            &*bridge,
            crate::gadget_status::HostNotes::new(
                "bounds-gadget",
                Arc::clone(&notes),
                collector.log(),
            ),
        );
        (bridge, notes)
    }

    fn slow_note_of(notes: &crate::gadget_status::ProblemNotes) -> Option<String> {
        notes
            .host_notes()
            .get("bounds-gadget")
            .and_then(|kept| {
                kept.iter()
                    .find(|note| note.kind == crate::gadget_status::HostNoteKind::SlowCall)
            })
            .map(|note| note.text.clone())
    }

    #[test]
    fn a_slow_call_of_a_running_gadget_shows_on_its_card_until_it_ends() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, notes) = noted_bridge(
            tmp.path(),
            crate::wasm::runtime::limits::GuestLimits {
                quick: std::time::Duration::from_secs(5),
                quick_slow: std::time::Duration::from_millis(20),
                tick: std::time::Duration::from_millis(5),
                ..Default::default()
            },
        );
        let searching = Arc::clone(&bridge);
        let search = std::thread::spawn(move || searching.search("sleep-300ms", None));

        let since = std::time::Instant::now();
        let shown = loop {
            if let Some(text) = slow_note_of(&notes) {
                break text;
            }
            assert!(!search.is_finished(), "the call ended without a note");
            assert!(
                since.elapsed() < std::time::Duration::from_secs(10),
                "no note"
            );
            std::thread::yield_now();
        };
        search.join().expect("the search ends");

        assert!(
            shown.starts_with("Its search has run for more than 20 ms."),
            "{shown}"
        );
        assert_eq!(slow_note_of(&notes), None, "the call is over");
        bridge.disable();
    }

    #[test]
    fn a_crash_at_the_backstop_leaves_no_slow_note() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, notes) = noted_bridge(
            tmp.path(),
            crate::wasm::runtime::limits::GuestLimits {
                quick: std::time::Duration::from_millis(300),
                quick_slow: std::time::Duration::from_millis(20),
                tick: std::time::Duration::from_millis(5),
                ..Default::default()
            },
        );

        assert!(bridge.search("loop", None).is_none());

        assert!(!bridge.instance_is_some(), "the loop crashed the gadget");
        assert_eq!(slow_note_of(&notes), None);
    }

    #[test]
    fn the_host_notes_handle_reaches_the_gadgets_sql_storage() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let storage = Arc::new(crate::caps::SqlStorageCap::new(
            tmp.path().join("storage.sqlite3"),
            Vec::new(),
            std::time::Duration::from_secs(10),
        ));
        let fixture_path = std::path::Path::new(FIXTURE_ROOT).join("lifecycle-only-gadget");
        let source: Arc<dyn GadgetSource + Send + Sync> =
            Arc::new(DirectorySource::open(&fixture_path).expect("open the fixture"));
        let manifest = source.manifest().clone();
        let bridge = WasmGadgetBridge::new(
            manifest,
            test_runtime(),
            LogContext::test_context(),
            source,
            tmp.path(),
            test_caps_with_sql(Some(Arc::clone(&storage))),
        )
        .expect("bridge construction");
        assert!(bridge.host_notes().is_none());
        assert!(storage.host_notes().is_none());

        let notes = Arc::new(crate::gadget_status::ProblemNotes::default());
        Gadget::set_host_notes(
            &bridge,
            crate::gadget_status::HostNotes::new(
                "lifecycle-only-gadget",
                Arc::clone(&notes),
                crate::console::Collector::new(true).log(),
            ),
        );
        storage
            .host_notes()
            .expect("the storage has the handle")
            .set(
                crate::gadget_status::HostNoteKind::SqlWorker,
                "A worker runs on",
            );
        bridge.host_notes().expect("the bridge has the handle").set(
            crate::gadget_status::HostNoteKind::SlowCall,
            "Its calls are slow",
        );
        assert_eq!(notes.host_notes()["lifecycle-only-gadget"].len(), 2);
    }

    // ---- the host's own records and error texts --------------------------

    fn ui_records(collector: &crate::console::Collector) -> Vec<String> {
        collector
            .records()
            .iter()
            .filter(|record| record.target == "gadget.ui")
            .map(|record| record.message.clone())
            .collect()
    }

    /// The limiter reads the real clock, so the test asks only what holds
    /// however slowly the calls come: the first repair is written, and a
    /// burst of them is not written in full.
    #[test]
    fn a_burst_of_repair_records_is_held_back_and_a_refusal_never() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
        let repair = format!(
            "{}view tree: row 3: dropped",
            crate::wasm::ui_tree::REPAIR_RECORD_PREFIX
        );
        let refusal = "refused the view's tree: too deep";
        let burst = 200;

        for _ in 0..burst {
            bridge.log_ui_record(repair.clone());
        }
        for _ in 0..burst {
            bridge.log_ui_record(refusal.to_owned());
        }

        let written = ui_records(&collector);
        let repairs = written.iter().filter(|record| **record == repair).count();
        let refusals = written.iter().filter(|record| *record == refusal).count();
        assert!(repairs >= 1, "the first repair is written");
        assert!(repairs < burst, "{repairs} of {burst} repairs were written");
        assert_eq!(refusals, burst, "a refusal is always written");
    }

    #[test]
    fn a_failed_lane_call_reads_as_the_text_its_caller_can_use() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
        let read = |error: LaneError| bridge.lane_failure("search", error).to_string();

        assert_eq!(
            read(LaneError::Failed("the index is gone".into())),
            "gadget search() returned error: the index is gone"
        );
        assert_eq!(read(LaneError::Closed), "the gadget was turned off");
        assert_eq!(
            read(LaneError::NotStarted),
            "the gadget did not answer in time"
        );
        assert_eq!(
            read(LaneError::NoAnswer),
            "the gadget is still working on it"
        );
        assert_eq!(
            read(LaneError::Panicked),
            "the gadget's call failed in the host"
        );

        // A call that crashed the gadget has its one line as the text.
        bridge.slot.crashed.store(true, Ordering::Relaxed);
        assert_eq!(read(LaneError::Failed("wasm trap".into())), "wasm trap");
    }

    #[test]
    fn a_settings_action_on_a_gadget_that_is_off_is_an_error() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");

        let error = Gadget::settings_action(&bridge, "refresh").expect_err("the gadget is off");

        assert_eq!(
            error.to_string(),
            "settings_action() called on disabled gadget"
        );
    }

    // ---- the start meets a cut --------------------------------------------

    #[test]
    fn a_cut_that_lands_while_the_instance_is_built_ends_the_start() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = test_bridge_collecting("minimal-gadget", tmp.path());
        let cut = Arc::clone(&bridge.slot.abort_requested);
        *bridge.slot.instantiating.lock().expect("not poisoned") =
            Some(Box::new(move || cut.store(true, Ordering::SeqCst)));

        let error = Gadget::enable(&bridge).expect_err("the start was cut");

        assert!(
            format!("{error:#}").contains("turned off while it started"),
            "{error:#}"
        );
        assert_start_undone(&bridge);
        assert_eq!(
            guest_disables(&collector),
            0,
            "the guest never started, so it has nothing to disable"
        );
    }

    #[test]
    fn a_start_whose_instance_left_the_slot_meanwhile_opens_no_lane() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = test_bridge_collecting("minimal-gadget", tmp.path());
        *bridge.after_guest_start.lock().expect("not poisoned") = Some(Box::new(|bridge| {
            drop(bridge.take_instance());
        }));

        crate::best_effort::discard(
            Gadget::enable(&bridge),
            "the start's outcome is not what the test looks at, the empty slot is",
        );

        assert_start_undone(&bridge);
    }

    // ---- the scheduler's loop -----------------------------------------------

    /// A schedule that is due every second.
    fn every_second() -> Schedule {
        Schedule::from_str("* * * * * *").expect("six cron fields parse")
    }

    #[test]
    fn the_scheduler_ends_at_a_fire_that_finds_the_gadget_without_a_lane() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = test_bridge("minimal-gadget", tmp.path()).expect("bridge");
        assert!(bridge.lane().is_none(), "the gadget never started");
        let slot = Arc::clone(&bridge.slot);

        finishes_within_ten_seconds(move || {
            crate::runtime::block_on(scheduler_loop(
                slot,
                vec![("tick".to_owned(), every_second())],
                Arc::new(AtomicBool::new(false)),
            ));
        });
    }

    #[test]
    fn the_scheduler_keeps_firing_while_the_gadget_has_a_lane() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (context, collector) = LogContext::test_context_collecting();
        let (bridge, _applied) = async_bridge_in(tmp.path(), context);
        let shutdown = Arc::new(AtomicBool::new(false));
        let looping = crate::runtime::spawn(scheduler_loop(
            Arc::clone(&bridge.slot),
            vec![("cleanup".to_owned(), every_second())],
            Arc::clone(&shutdown),
        ));
        let ran = || {
            collector
                .records()
                .iter()
                .filter(|record| record.target == "gadget.task")
                .count()
        };

        let fired_twice = eventually(std::time::Duration::from_secs(60), || ran() >= 2);
        shutdown.store(true, Ordering::Relaxed);

        assert!(fired_twice, "the loop stopped after {} fire(s)", ran());
        crate::runtime::block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), looping)
                .await
                .expect("the loop sees the shutdown flag")
                .expect("the loop does not panic");
        });
    }

    /// Polls `condition` every 10 ms until it holds or `limit` passes.
    fn eventually(limit: std::time::Duration, mut condition: impl FnMut() -> bool) -> bool {
        let deadline = std::time::Instant::now() + limit;
        while !condition() {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        true
    }

    // ---- the lane's target over a real instance -------------------------------

    /// Stands in for the slot: keeps what the target hands it.
    #[derive(Default)]
    struct RecordedLinks {
        honoured: Mutex<Vec<(Option<crate::gadgets::UserStamp>, Vec<Effect>)>>,
        failures: Mutex<Vec<String>>,
    }

    impl SlotLinks for RecordedLinks {
        fn guest_failed(&self, _instance: &Arc<WasmGadgetInstance>, error: &anyhow::Error) {
            self.failures
                .lock()
                .expect("not poisoned")
                .push(error.to_string());
        }

        fn honour(&self, stamp: Option<crate::gadgets::UserStamp>, effects: Vec<Effect>) {
            self.honoured
                .lock()
                .expect("not poisoned")
                .push((stamp, effects));
        }
    }

    struct TargetRig {
        target: GuestTarget,
        /// `None` when the target was built over links that are gone.
        links: Option<Arc<RecordedLinks>>,
        table: Arc<RequestTable>,
        collector: crate::console::Collector,
        bridge: Arc<WasmGadgetBridge>,
        _tmp: tempfile::TempDir,
    }

    impl TargetRig {
        fn honoured(&self) -> Vec<(Option<crate::gadgets::UserStamp>, Vec<Effect>)> {
            std::mem::take(
                &mut *self
                    .links
                    .as_ref()
                    .expect("the links are alive")
                    .honoured
                    .lock()
                    .expect("not poisoned"),
            )
        }

        fn failures(&self) -> Vec<String> {
            self.links
                .as_ref()
                .expect("the links are alive")
                .failures
                .lock()
                .expect("not poisoned")
                .clone()
        }

        /// The records of `target` as level and message.
        fn records(&self, target: &str) -> Vec<(Level, String)> {
            self.collector
                .records()
                .iter()
                .filter(|record| record.target == target)
                .map(|record| (record.level, record.message.clone()))
                .collect()
        }
    }

    /// A target of the fixture's instance, taking its calls itself and
    /// reporting to links the test reads. `links_alive` false builds it over
    /// links that were dropped, as a gadget torn down meanwhile leaves them.
    fn target_rig(fixture: &str, links_alive: bool) -> TargetRig {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, collector) = collecting_bridge(fixture, tmp.path());
        target_rig_over(Arc::new(bridge), collector, tmp, links_alive)
    }

    fn target_rig_over(
        bridge: Arc<WasmGadgetBridge>,
        collector: crate::console::Collector,
        tmp: tempfile::TempDir,
        links_alive: bool,
    ) -> TargetRig {
        let instance = bridge
            .current_instance()
            .expect("an enabled gadget has an instance");
        let clock: Arc<dyn crate::wasm::runtime::clock::Clock> = Arc::new(SystemClock);
        let table = Arc::new(RequestTable::new(
            Arc::new(AtomicU64::new(0)),
            Arc::clone(&clock),
            |_| {},
        ));
        let links = Arc::new(RecordedLinks::default());
        let as_links: Arc<dyn SlotLinks> = Arc::clone(&links) as _;
        let weak = Arc::downgrade(&as_links);
        drop(as_links);
        let target = GuestTarget::new(
            instance,
            Arc::clone(&table),
            weak,
            clock,
            bridge.console.clone(),
            Arc::new(RuntimeTimers),
            Arc::new(LaneLink::default()),
        );
        TargetRig {
            target,
            links: links_alive.then_some(links),
            table,
            collector,
            bridge,
            _tmp: tmp,
        }
    }

    fn setting_event() -> Queued {
        Queued {
            event: Event::Setting {
                key: "theme".into(),
                value: "\"dark\"".into(),
            },
            stamp: None,
        }
    }

    /// An update whose commands are `effects`, one command each.
    fn update_of(
        effects: Vec<crate::wasm::bindings::torchsnap::gadget::ui_types::Effect>,
    ) -> GadgetUpdate {
        GadgetUpdate {
            effects: effects.into_iter().map(|effect| vec![effect]).collect(),
            subscriptions: Vec::new(),
            wake: Vec::new(),
            wake_gadget: false,
            props: Vec::new(),
        }
    }

    fn fresh_stamp() -> crate::gadgets::UserStamp {
        crate::gadgets::UserStamp {
            value: 1,
            user_event_at: std::time::Instant::now(),
        }
    }

    #[test]
    fn a_view_call_the_gadget_answers_with_an_error_is_the_sessions_error() {
        let rig = target_rig("minimal-gadget", true);
        let request = crate::views::OpenView {
            view: "list".into(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        };

        let outcome = rig
            .target
            .open_session(crate::views::SessionId(7), &request);

        assert_eq!(
            outcome.reply.err().as_deref(),
            Some("the fixture has no views")
        );
        assert!(!outcome.wake_gadget, "an error wakes nobody");
    }

    #[test]
    fn a_stats_call_that_traps_is_the_error_text_and_reaches_the_slot() {
        let rig = target_rig("trapping-calls-gadget", true);
        let instance = rig.bridge.current_instance().expect("enabled");
        instance
            .update(&[act("trap")])
            .expect_err("the call traps and poisons the store");

        let answer = rig.target.stats("anything");

        let Err(text) = answer else {
            panic!("the poisoned store cannot answer");
        };
        assert_eq!(
            text,
            "call the gadget's stats(): wasm trap: cannot enter component instance"
        );
        assert_eq!(rig.failures(), [text], "the slot heard of the failure");
    }

    #[test]
    fn a_task_the_gadget_failed_writes_an_error_record_with_its_name_and_cause() {
        let rig = target_rig("minimal-gadget", true);
        let events = [Queued {
            event: Event::Scheduled("nightly".into()),
            stamp: None,
        }];

        rig.target.settle(&events, &Err("the disk is full".into()));

        let name = &rig.bridge.gadget_id;
        let records: Vec<_> = rig
            .collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.task")
            .collect();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].level, Level::Error);
        assert_eq!(
            records[0].message,
            format!("{name} task \"nightly\" failed")
        );
        let field = |wanted: &str| {
            records[0]
                .fields
                .iter()
                .find(|(key, _)| key == wanted)
                .map(|(_, value)| value.to_string())
                .unwrap_or_else(|| panic!("the record has the field {wanted}"))
        };
        assert_eq!(field("task"), "nightly");
        assert_eq!(field("error"), "\"the disk is full\"");
        assert!(rig.honoured().is_empty());
    }

    #[test]
    fn the_effects_of_a_background_call_with_no_meaning_there_are_counted_and_the_rest_honoured() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", true);
        let update = update_of(vec![
            Wit::CloseView,
            Wit::Select("row".into()),
            Wit::CloseView,
            Wit::RerunQuery,
        ]);

        rig.target.settle(&[setting_event()], &Ok(update));

        let warned: Vec<String> = rig
            .records("gadget.effect")
            .into_iter()
            .map(|(_, message)| message)
            .collect();
        assert_eq!(
            warned,
            [
                format!(
                    "Dropped 2 {} effect(s) of a background call: they have no meaning there",
                    Effect::CloseView.name()
                ),
                format!(
                    "Dropped 1 {} effect(s) of a background call: they have no meaning there",
                    Effect::Select(String::new()).name()
                ),
            ]
        );
        let record = rig
            .collector
            .records()
            .into_iter()
            .find(|record| record.target == "gadget.effect")
            .expect("a record");
        let field = |wanted: &str| {
            record
                .fields
                .iter()
                .find(|(key, _)| key == wanted)
                .map(|(_, value)| value.to_string())
                .unwrap_or_else(|| panic!("the record has the field {wanted}"))
        };
        assert_eq!(field("effect"), Effect::CloseView.name());
        assert_eq!(field("count"), "2");
        assert_eq!(rig.honoured(), vec![(None, vec![Effect::RerunQuery])]);
    }

    #[test]
    fn a_background_call_under_a_live_stamp_may_dismiss() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", true);
        let stamp = fresh_stamp();
        let events = [Queued {
            event: Event::Completed(3),
            stamp: Some(stamp),
        }];

        rig.target
            .settle(&events, &Ok(update_of(vec![Wit::Dismiss])));

        assert_eq!(rig.honoured(), vec![(Some(stamp), vec![Effect::Dismiss])]);
        assert!(rig.records("gadget.effect").is_empty());
    }

    #[test]
    fn effects_to_honour_after_the_gadget_was_torn_down_leave_a_debug_record() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", false);

        rig.target
            .settle(&[setting_event()], &Ok(update_of(vec![Wit::RerunQuery])));

        assert_eq!(
            rig.records("gadget.lane"),
            [(
                Level::Debug,
                "the gadget was torn down before its effects were applied".to_owned()
            )]
        );
    }

    #[test]
    fn a_late_answer_names_the_call_it_belongs_to() {
        let rig = target_rig("minimal-gadget", true);
        let took = std::time::Duration::from_millis(3_200);
        let call = |event| Queued { event, stamp: None };
        let cases = [
            (Event::Action("go".into()), "An action"),
            (Event::Shortcut("open".into()), "A shortcut"),
            (Event::SettingsAction("item".into()), "A settings action"),
            (
                Event::Setting {
                    key: "k".into(),
                    value: "1".into(),
                },
                "A call",
            ),
        ];

        for (event, what) in cases {
            rig.target
                .settle_late(&[call(event)], Err("too slow".into()), took);

            let last = rig.records("gadget.lane").pop().expect("a record");
            assert_eq!(
                last,
                (
                    Level::Warn,
                    format!(
                        "{what} answered with an error after 3.2 s, when its caller had \
                         stopped waiting: too slow"
                    )
                )
            );
        }
    }

    #[test]
    fn a_late_answer_applies_what_has_meaning_and_names_what_it_dropped() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", true);
        let stamp = fresh_stamp();
        let events = [Queued {
            event: Event::Action("go".into()),
            stamp: Some(stamp),
        }];
        let took = std::time::Duration::from_millis(12_340);

        rig.target.settle_late(
            &events,
            Ok(update_of(vec![Wit::Dismiss, Wit::CloseView])),
            took,
        );

        assert_eq!(
            rig.records("gadget.lane"),
            [(
                Level::Warn,
                format!(
                    "An action answered after 12.3 s, when its caller had stopped waiting; \
                     applied: {}; dropped: {}",
                    Effect::Dismiss.name(),
                    Effect::CloseView.name()
                )
            )]
        );
        assert_eq!(rig.honoured(), vec![(Some(stamp), vec![Effect::Dismiss])]);
    }

    #[test]
    fn a_late_answer_with_nothing_to_apply_hands_nothing_on() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", true);
        let events = [Queued {
            event: Event::Shortcut("open".into()),
            stamp: None,
        }];

        rig.target.settle_late(
            &events,
            Ok(update_of(vec![Wit::CloseView])),
            std::time::Duration::from_secs(5),
        );

        assert_eq!(
            rig.records("gadget.lane"),
            [(
                Level::Warn,
                format!(
                    "A shortcut answered after 5.0 s, when its caller had stopped waiting; \
                     applied: none; dropped: {}",
                    Effect::CloseView.name()
                )
            )]
        );
        assert!(rig.honoured().is_empty(), "no empty list reaches the slot");
    }

    #[test]
    fn a_late_answer_after_the_gadget_was_torn_down_leaves_a_debug_record() {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect as Wit;
        let rig = target_rig("minimal-gadget", false);
        let events = [Queued {
            event: Event::Action("go".into()),
            stamp: Some(fresh_stamp()),
        }];

        rig.target.settle_late(
            &events,
            Ok(update_of(vec![Wit::Dismiss])),
            std::time::Duration::from_secs(1),
        );

        let debug: Vec<String> = rig
            .records("gadget.lane")
            .into_iter()
            .filter(|(level, _)| *level == Level::Debug)
            .map(|(_, message)| message)
            .collect();
        assert_eq!(
            debug,
            ["the gadget was torn down before its effects were applied"]
        );
    }

    #[test]
    fn a_dropped_completion_cancels_its_request() {
        use crate::wasm::runtime::requests::{Kind, Outcome, RequestOwner, Stop, Work};
        let rig = target_rig("minimal-gadget", true);
        let id = rig
            .table
            .start(
                Work {
                    kind: Kind::Sleep,
                    future: Box::pin(std::future::pending::<Outcome>()),
                    stop: Stop::Drop,
                },
                None,
                RequestOwner::Gadget,
            )
            .expect("the table takes the request");
        assert_eq!(rig.table.open_requests(), 1);

        rig.target.drop_completion(id);

        assert_eq!(rig.table.open_requests(), 0);
    }

    #[test]
    fn the_effects_of_a_view_reach_the_slot_without_a_stamp_or_a_debug_record_when_it_is_gone() {
        let rig = target_rig("minimal-gadget", true);
        rig.target
            .honour_view_effects(vec![Effect::RerunQuery, Effect::Dismiss]);
        assert_eq!(
            rig.honoured(),
            vec![(None, vec![Effect::RerunQuery, Effect::Dismiss])]
        );

        let gone = target_rig("minimal-gadget", false);
        gone.target.honour_view_effects(vec![Effect::RerunQuery]);
        assert_eq!(
            gone.records("gadget.lane"),
            [(
                Level::Debug,
                "the gadget was torn down before its effects were applied".to_owned()
            )]
        );
    }

    #[test]
    fn a_close_the_guest_never_finishes_reports_the_failure_to_the_slot() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let bridge = views_bridge_under(
            tmp.path(),
            crate::wasm::runtime::limits::GuestLimits {
                quick: std::time::Duration::from_millis(200),
                tick: std::time::Duration::from_millis(5),
                ..Default::default()
            },
        );
        let (id, _received) = open_list(&bridge);
        let lane = bridge.lane().expect("lane");
        Gadget::view_sessions(&*bridge).expect("sessions").send(
            id,
            crate::views::UiEvent::Action("\"StickOnClose\"".into()),
            None,
        );
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        let rig = target_rig_over(
            Arc::clone(&bridge),
            crate::console::Collector::new(true),
            tmp,
            true,
        );

        rig.target.close_session(id);

        assert_eq!(rig.failures().len(), 1, "the cut close reached the slot");
        Gadget::disable(&*bridge);
    }

    // ---- the link from the timers and requests to the lane ------------------

    #[test]
    fn a_tick_ends_its_timer_when_the_lane_is_unbound_or_closed() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let (bridge, _collector) = collecting_bridge("minimal-gadget", tmp.path());
        let lane = bridge.lane().expect("an enabled gadget has a lane");
        let link = LaneLink::default();
        assert!(!link.tick("poll"), "no lane is bound yet");

        link.bind(&lane);
        assert!(link.tick("poll"), "an open lane takes the tick");
        assert!(lane.wait_idle(std::time::Duration::from_secs(10)));
        Gadget::disable(&bridge);

        assert!(lane.is_closed());
        assert!(!link.tick("poll"), "a closed lane ends the timer");
    }

    #[test]
    fn a_completion_for_a_lane_that_was_never_bound_is_dropped() {
        use crate::wasm::runtime::requests::{Completion, RequestOwner};

        LaneLink::default().completed(Completion {
            id: 1,
            owner: RequestOwner::Gadget,
            stamp: None,
        });
    }
}
