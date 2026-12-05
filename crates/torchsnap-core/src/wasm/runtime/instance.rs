// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WasmGadgetInstance — one per loaded gadget
//
// Wraps the wasmtime `Store<GadgetState>` plus the typed
// `bindings::Gadget` and the gadget's console handle. Per-call
// guest dispatch (enable / disable / search / execute /
// handle_message / run_task / on_setting_changed) lives
// here.
//
// Caps are injected at construction via `instantiate()`.
// `clear_caps` handles lifecycle cleanup at disable time.
// =========================================================

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wasmtime::Store;

use crate::console::{Level, Log, Operation};
use crate::gadgets::GadgetMessage;

use super::epoch::{CallTiming, RunningCall};
use super::exports::{GadgetExports, missing_export};
use super::into_anyhow;
use super::lane::{Event, Queued, call_stamp};
use super::limits::GuestExport;
use super::requests::{RequestAccess, RequestTable, Stamp};
use super::state::GadgetState;
use crate::wasm::bindings::exports::torchsnap::gadget::gadget_events as wit_events;

/// A loaded WASM gadget instance.
///
/// Wraps the wasmtime Store and typed Gadget bindings. All
/// guest calls go through the Mutex-protected Store to
/// satisfy `Send + Sync` requirements.
///
/// `search_generation` powers a per-instance "latest-wins"
/// elision pattern around the store mutex. WASM components
/// are single-threaded by spec, so search calls serialize on
/// `store.lock()`. When a guest's host import blocks for
/// seconds (e.g. `website-metadata::lookup` in `Blocking`
/// mode), every later keystroke's search call queues on
/// the mutex behind it. Without elision, FIFO drains every
/// queued call after the slow one releases — wasting compute
/// on results the launcher would discard by generation
/// anyway, and delaying the user's *current* query's call
/// behind a chain of stale ones. Each `search()` entry
/// monotonically increments this counter and re-reads it
/// after acquiring the mutex; if a newer call registered
/// during the wait, the older one short-circuits with an
/// empty result instead of running.
pub struct WasmGadgetInstance {
    pub(crate) store: Mutex<Store<GadgetState>>,
    pub(crate) exports: GadgetExports,
    pub(crate) console: Log,
    pub(crate) search_generation: AtomicU64,
    /// Sets the time limit of every guest call.
    timing: Arc<CallTiming>,
}

impl WasmGadgetInstance {
    /// Build a `WasmGadgetInstance` from the parts produced
    /// by `WasmRuntime::instantiate`. Crate-private — the
    /// only legitimate caller is the engine.
    pub(crate) fn from_parts(
        store: Store<GadgetState>,
        exports: GadgetExports,
        console: Log,
        timing: Arc<CallTiming>,
    ) -> Self {
        Self {
            store: Mutex::new(store),
            exports,
            console,
            search_generation: AtomicU64::new(0),
            timing,
        }
    }

    /// Apply a closure to a mutable reference to the gadget's
    /// `GadgetState`, holding the store lock for its duration.
    /// The single chokepoint every capability setter routes
    /// through, so the lock-acquire / `data_mut()` pattern
    /// lives in one place.
    pub(crate) fn with_state_mut<R>(&self, f: impl FnOnce(&mut GadgetState) -> R) -> R {
        let mut store = self.store.lock().expect("store not poisoned");
        f(store.data_mut())
    }
}

// =========================================================
// Capability lifecycle
// =========================================================

impl WasmGadgetInstance {
    /// Install the gadget source for asset resolution. Called
    /// by the bridge at `enable()`.
    pub fn set_gadget_source(
        &self,
        source: std::sync::Arc<dyn crate::wasm::source::GadgetSource + Send + Sync>,
    ) {
        self.with_state_mut(|state| state.gadget_source = Some(source));
    }

    /// Clean up WASM-specific lifecycle state at disable time.
    /// Drains SQL handle reps from the resource table, clears
    /// the gadget source.
    pub fn clear_caps(&self) {
        self.with_state_mut(|state| {
            state.gadget_source = None;
            let reps = std::mem::take(&mut state.sql_handle_reps);
            for rep in reps {
                let resource: wasmtime::component::Resource<super::host::sql::SqlHandleEntry> =
                    wasmtime::component::Resource::new_own(rep);
                crate::best_effort::discard(
                    state.wasi_table.delete(resource),
                    "a handle the guest already dropped is not in the table",
                );
            }
        });
    }
}

// =========================================================
// Guest call dispatch
//
// Each method here invokes one WIT export on the guest.
// The outer `Result` is for wasmtime trap / serialization
// errors; for exports that return their own `Result` (e.g.
// `handle-message`, `run-task`), the inner result is the
// gadget's success/error arm.
//
// Every call holds the store mutex for its full duration —
// that is the ordering invariant the host import
// implementations rely on (no concurrent access to
// `GadgetState` is possible while a guest call is running).
//
// Each call opens its console operation before it asks for the
// mutex, so the time spent waiting behind another call is part of
// the record (`wait`) and a call stuck behind a hung one is
// reported by the collector's "still running" check. The
// operation's id goes into `GadgetState` while the lock is held, so
// the records the guest writes during the call carry it.
// =========================================================

/// Waits shorter than this are not worth a field.
const REPORTED_WAIT: Duration = Duration::from_millis(1);

/// The store mutex, held for one guest call, with the call's
/// operation written into the store's state.
struct GuestCall<'a> {
    store: MutexGuard<'a, Store<GadgetState>>,
    /// Keeps the epoch ticking while the call runs.
    _running: RunningCall,
    /// The bounds the call ran under, to tell the user which one it hit.
    bounds: CallBounds,
}

/// The bounds one guest call ran under.
pub(super) struct CallBounds {
    pub(super) time_limit: Duration,
    pub(super) memory_bytes: usize,
}

impl Deref for GuestCall<'_> {
    type Target = Store<GadgetState>;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl DerefMut for GuestCall<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.store
    }
}

impl GuestCall<'_> {
    /// Turn the error of a failed call into a [`GuestCallFailed`] that names
    /// the bound the call hit, if it hit one.
    fn trapped(&self, op: &Operation, step: &'static str, trap: wasmtime::Error) -> anyhow::Error {
        let bound = self.bound_hit(&trap);
        trapped_because(op, step, trap, bound)
    }

    /// The error of a failed `enable()`, which Settings show to the user.
    fn guest_trapped(&self, error: wasmtime::Error) -> anyhow::Error {
        let bound = self.bound_hit(&error);
        guest_trapped_because(error, bound)
    }

    fn bound_hit(&self, error: &wasmtime::Error) -> Option<String> {
        bound_hit(self.store.data(), &self.bounds, error)
    }
}

/// Which bound ended the call, when one did. A refused growth only counts
/// when it ended in an abort: a guest can survive one and fail for another
/// reason later in the call.
pub(super) fn bound_hit(
    state: &GadgetState,
    bounds: &CallBounds,
    error: &wasmtime::Error,
) -> Option<String> {
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::Interrupt) if state.budget.stopped_at_ceiling() => Some(format!(
            "ran longer than {} in all, time in calls to the host included",
            describe_duration(state.budget.ceiling())
        )),
        Some(wasmtime::Trap::Interrupt) => Some(format!(
            "ran longer than its time limit of {}",
            describe_duration(bounds.time_limit)
        )),
        Some(wasmtime::Trap::UnreachableCodeReached) if state.limiter.denied() => Some(format!(
            "grew past its memory limit of {} MiB",
            bounds.memory_bytes / (1024 * 1024)
        )),
        _ => None,
    }
}

/// A limit as a person reads it: "2 s" or "100 ms".
fn describe_duration(duration: Duration) -> String {
    let millis = duration.as_millis();
    if millis.is_multiple_of(1000) {
        format!("{} s", millis / 1000)
    } else {
        format!("{millis} ms")
    }
}

impl Drop for GuestCall<'_> {
    fn drop(&mut self) {
        let state = self.store.data_mut();
        state.current_op = None;
        state.request_access = RequestAccess::NONE;
        state.call_stamp = None;
        // The outcomes this call was told of and did not take go.
        if let Some(requests) = &state.requests {
            requests.end_call();
        }
    }
}

impl WasmGadgetInstance {
    fn gadget_name(&self) -> &str {
        self.console.gadget().unwrap_or("gadget")
    }

    /// Take the store mutex for one guest call of `op`.
    ///
    /// The call's time limit starts here, once the mutex is held: the wait
    /// behind another call is not guest compute.
    fn begin_call(&self, op: &Operation, export: GuestExport) -> GuestCall<'_> {
        self.begin_call_stamped(op, export, None)
    }

    /// `begin_call` for a call whose requests inherit `stamp`.
    fn begin_call_stamped(
        &self,
        op: &Operation,
        export: GuestExport,
        stamp: Option<Stamp>,
    ) -> GuestCall<'_> {
        let asked = Instant::now();
        let mut store = self.store.lock().expect("store not poisoned");
        let waited = asked.elapsed();
        if waited > REPORTED_WAIT {
            op.field("wait", waited);
        }
        store.data_mut().current_op = op.id();
        store.data_mut().limiter.reset_denied();
        store.data_mut().request_access = RequestAccess::of(export);
        store.data_mut().call_stamp = stamp;
        let running = self.timing.begin(&mut store, export.class());
        GuestCall {
            store,
            _running: running,
            bounds: CallBounds {
                time_limit: self.timing.limits().limit(export.class()),
                memory_bytes: self.timing.limits().memory_bytes,
            },
        }
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the bridge uses it once the host routes through gadget-events"
    )
)]
impl WasmGadgetInstance {
    /// The table the gadget's `requests` imports use. Set by the bridge
    /// once the instance is built.
    pub(crate) fn set_requests(&self, table: Arc<RequestTable>) {
        self.with_state_mut(|state| state.requests = Some(table));
    }

    /// Call the guest's `gadget-events.describe` export.
    pub(crate) fn describe(&self) -> anyhow::Result<wit_events::GadgetInfo> {
        let guest = self.gadget_events()?;
        let op = self.console.op("gadget.describe");
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsDescribe);
        let result = guest
            .call_describe(&mut *call)
            .map_err(|trap| call.trapped(&op, "call the gadget's describe()", trap));
        drop(call);
        match &result {
            Ok(_) => op.finish_at(
                Level::Debug,
                format!("{} described itself", self.gadget_name()),
            ),
            Err(error) => op.fail(
                format!("{} could not describe itself", self.gadget_name()),
                error,
            ),
        }
        result
    }

    /// Call the guest's `gadget-events.update` export with `events`, oldest
    /// first, or with none. The outer `Result` is for traps; the inner one
    /// is the gadget's own answer. Requests the call starts inherit the
    /// newest stamp among the events.
    pub(crate) fn update(
        &self,
        events: &[Queued],
    ) -> anyhow::Result<Result<wit_events::GadgetUpdate, String>> {
        let guest = self.gadget_events()?;
        let op = self.console.op("gadget.update");
        op.field("events", events.len());
        let mut call =
            self.begin_call_stamped(&op, GuestExport::GadgetEventsUpdate, call_stamp(events));
        // The completions are handed over now that the store is held: a
        // search that runs in between cannot end the call that was told.
        if let Some(requests) = call.data().requests.clone() {
            for queued in events {
                if let Event::Completed(id) = queued.event {
                    requests.deliver(id);
                }
            }
        }
        let wit: Vec<wit_events::GadgetEvent> = events
            .iter()
            .map(|queued| wit_event(&queued.event))
            .collect();
        let result = guest
            .call_update(&mut *call, &wit)
            .map_err(|trap| call.trapped(&op, "call the gadget's update()", trap));
        drop(call);
        match &result {
            Ok(Ok(_)) => op.finish_at(
                Level::Debug,
                format!("{} took {} events", self.gadget_name(), events.len()),
            ),
            Ok(Err(message)) => op.fail(
                format!("{} answered an update with an error", self.gadget_name()),
                message,
            ),
            Err(error) => op.fail(
                format!("{} could not take its events", self.gadget_name()),
                error,
            ),
        }
        result
    }

    /// Call the guest's `gadget-events.stats` export for a settings page
    /// item.
    #[allow(clippy::type_complexity)]
    pub(crate) fn stats(
        &self,
        item: &str,
    ) -> anyhow::Result<Result<Vec<wit_events::StatRow>, String>> {
        let guest = self.gadget_events()?;
        let op = self.console.op("gadget.stats");
        op.field("item", item);
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsStats);
        let result = guest
            .call_stats(&mut *call, item)
            .map_err(|trap| call.trapped(&op, "call the gadget's stats()", trap));
        drop(call);
        match &result {
            Ok(Ok(_)) => op.finish_at(
                Level::Debug,
                format!("{} answered stats for \"{item}\"", self.gadget_name()),
            ),
            Ok(Err(message)) => op.fail(
                format!(
                    "{} could not answer stats for \"{item}\"",
                    self.gadget_name()
                ),
                message,
            ),
            Err(error) => op.fail(
                format!(
                    "{} could not answer stats for \"{item}\"",
                    self.gadget_name()
                ),
                error,
            ),
        }
        result
    }

    fn gadget_events(&self) -> anyhow::Result<&wit_events::Guest> {
        self.exports
            .gadget_events
            .as_ref()
            .ok_or_else(|| missing_export("gadget-events"))
    }
}

impl WasmGadgetInstance {
    /// Call the guest's `enable` export.
    pub fn enable(&self) -> anyhow::Result<()> {
        let op = self.console.op("gadget.enable");
        let mut call = self.begin_call(&op, GuestExport::Enable);
        let result = self
            .exports
            .lifecycle
            .call_enable(&mut *call)
            .map_err(|trap| call.guest_trapped(trap))
            .and_then(|outcome| outcome.map_err(guest_returned_error));
        drop(call);
        match &result {
            Ok(()) => op.finish(format!("Enabled {}", self.gadget_name())),
            Err(error) => op.fail(
                format!("{} could not be enabled", self.gadget_name()),
                error,
            ),
        }
        result
    }

    /// Call the guest's `disable` export.
    pub fn disable(&self) -> anyhow::Result<()> {
        let op = self.console.op("gadget.disable");
        let mut call = self.begin_call(&op, GuestExport::Disable);
        let result = self
            .exports
            .lifecycle
            .call_disable(&mut *call)
            .map_err(|trap| call.trapped(&op, "call the gadget's disable()", trap));
        drop(call);
        match &result {
            Ok(()) => op.finish(format!("Disabled {}", self.gadget_name())),
            Err(error) => op.fail(
                format!("{} could not be disabled", self.gadget_name()),
                error,
            ),
        }
        result
    }

    /// Call the guest's `on-setting-changed` export. Used by
    /// the bridge's `setting_changed` trait override after the
    /// host's `CoalescingDispatcher` has deduplicated rapid
    /// writes to the same key.
    pub fn on_setting_changed(&self, key: &str, value: &str) -> anyhow::Result<()> {
        // A gadget without the export has no use for the change.
        let Some(guest) = &self.exports.setting_events else {
            return Ok(());
        };
        let op = self.console.op("gadget.setting");
        op.field("key", key);
        let mut call = self.begin_call(&op, GuestExport::OnSettingChanged);
        let result = guest
            .call_on_setting_changed(&mut *call, key, value)
            .map_err(|trap| call.trapped(&op, "call the gadget's on_setting_changed()", trap));
        drop(call);
        match &result {
            Ok(()) => op.finish_at(
                Level::Debug,
                format!("{} took the change of \"{key}\"", self.gadget_name()),
            ),
            Err(error) => op.fail(
                format!(
                    "{} could not take the change of \"{key}\"",
                    self.gadget_name()
                ),
                error,
            ),
        }
        result
    }

    /// Call the guest's `shortcut-pressed` export for the shortcut `id`
    /// declared in the manifest. A gadget error comes back as `Err`
    /// with the gadget's text.
    pub fn shortcut_pressed(
        &self,
        id: &str,
    ) -> anyhow::Result<crate::commands::types::NativeOutcome> {
        let Some(guest) = &self.exports.shortcuts else {
            return Err(missing_export("shortcuts"));
        };
        let op = self.console.op("gadget.shortcut");
        op.field("shortcut", id);
        let mut call = self.begin_call(&op, GuestExport::ShortcutPressed);
        let result = guest
            .call_shortcut_pressed(&mut *call, id)
            .map_err(|trap| call.trapped(&op, "call the gadget's shortcut_pressed()", trap));
        drop(call);

        let outcome = match result {
            Ok(Ok(effects)) => Ok(crate::wasm::bindings::outcome_of(effects, &self.console)),
            Ok(Err(msg)) => Err(anyhow::anyhow!(
                "gadget shortcut_pressed() returned error: {msg}"
            )),
            Err(error) => Err(error),
        };
        match &outcome {
            Ok(_) => op.finish_at(
                Level::Debug,
                format!("{} took the press of \"{id}\"", self.gadget_name()),
            ),
            // The host's shortcut dispatch writes the Error record for
            // a failed press, whoever owns the gadget.
            Err(_) => op.discard(),
        }
        outcome
    }

    /// Call the guest's `tasks::run-task` export.
    ///
    /// Used by the per-gadget scheduler loop to fire a
    /// scheduled task. The `task_id` matches a `[[tasks]]`
    /// entry from the manifest. The gadget dispatches by
    /// name and runs whatever work the task is supposed to
    /// do.
    ///
    /// The outer `Result` is for wasmtime trap /
    /// serialization errors; the inner
    /// `Result<(), String>` is the gadget's own
    /// success/error arm. Returning `Err(string)` is
    /// recorded as an Error and does not auto-disable the
    /// gadget.
    #[allow(clippy::type_complexity)]
    pub fn run_task(&self, task_id: &str) -> anyhow::Result<Result<(), String>> {
        let Some(guest) = &self.exports.tasks else {
            return Err(missing_export("tasks"));
        };
        let op = self.console.op("gadget.task");
        op.field("task", task_id);
        let mut call = self.begin_call(&op, GuestExport::RunTask);
        let result = guest
            .call_run_task(&mut *call, task_id)
            .map_err(|trap| call.trapped(&op, "call the gadget's run_task()", trap));
        drop(call);
        let subject = format!("{} task \"{task_id}\"", self.gadget_name());
        match &result {
            Ok(Ok(())) => op.finish(format!("{} ran task \"{task_id}\"", self.gadget_name())),
            Ok(Err(message)) => op.fail(format!("{subject} failed"), message),
            Err(error) => op.fail(format!("{subject} failed"), error),
        }
        result
    }

    /// Call the guest's `messaging::handle-message` export.
    ///
    /// `payload` is a JSON-encoded string (the gadget parses
    /// it on its side). The returned outer `Result` is for
    /// wasmtime trap / serialization errors; the inner
    /// `Result<String, String>` is the gadget's own
    /// success/error arm. The success arm is the
    /// JSON-encoded response string.
    #[allow(clippy::type_complexity)]
    pub fn handle_message(
        &self,
        method: &str,
        payload: &str,
    ) -> anyhow::Result<Result<String, String>> {
        let Some(guest) = &self.exports.messaging else {
            return Err(missing_export("messaging"));
        };
        let op = self.console.op("gadget.message");
        op.field("method", method);
        op.field("bytes", payload.len());
        let mut call = self.begin_call(&op, GuestExport::HandleMessage);
        let result = guest
            .call_handle_message(&mut *call, method, payload)
            .map_err(|trap| call.trapped(&op, "call the gadget's handle_message()", trap));
        drop(call);
        match &result {
            Ok(Ok(_)) => op.finish_at(
                Level::Debug,
                format!("{} handled \"{method}\"", self.gadget_name()),
            ),
            Ok(Err(message)) => op.fail(
                format!("{} answered \"{method}\" with an error", self.gadget_name()),
                message,
            ),
            Err(error) => op.fail(
                format!("{} could not handle \"{method}\"", self.gadget_name()),
                error,
            ),
        }
        result
    }

    /// Call the guest's `entries` export and convert to native types.
    pub fn entries(&self) -> anyhow::Result<Vec<crate::commands::types::CatalogEntry>> {
        let Some(guest) = &self.exports.search else {
            return Ok(Vec::new());
        };
        let op = self.console.op("gadget.entries");
        let mut call = self.begin_call(&op, GuestExport::Entries);
        let wit_entries = guest
            .call_entries(&mut *call)
            .map_err(|trap| call.trapped(&op, "call the gadget's entries()", trap));
        drop(call);
        match wit_entries {
            Ok(wit_entries) => {
                let entries: Vec<crate::commands::types::CatalogEntry> =
                    wit_entries.into_iter().map(Into::into).collect();
                op.field("count", entries.len());
                op.finish(format!(
                    "{} returned {} entries",
                    self.gadget_name(),
                    entries.len()
                ));
                Ok(entries)
            }
            Err(error) => {
                op.fail(
                    format!("{} could not list its entries", self.gadget_name()),
                    &error,
                );
                Err(error)
            }
        }
    }

    /// Call the guest's `search` export and convert to native types.
    ///
    /// Implements the latest-wins elision described on
    /// [`WasmGadgetInstance`]: each call registers its own
    /// generation, then re-checks after acquiring the store
    /// mutex. When a newer call has overtaken us during the
    /// wait — typical when a previous call is mid-way through
    /// a long blocking host import — we return an empty
    /// `Results` payload instead of executing the stale guest
    /// call. The launcher's per-search generation check
    /// would discard our result anyway, so
    /// the work would be pure waste and would block the
    /// user's actually-current query from progressing.
    ///
    /// A search runs per keystroke in every gadget, so a call that
    /// succeeds writes no record of its own: the search layer writes
    /// one for the whole search. A failure writes one.
    pub fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
    ) -> anyhow::Result<crate::commands::types::GadgetResponse> {
        use crate::commands::types::GadgetResponse;

        let Some(guest) = &self.exports.search else {
            return Ok(GadgetResponse::Results(vec![]));
        };

        let my_gen = self.search_generation.fetch_add(1, Ordering::AcqRel) + 1;

        let op = self.console.op("gadget.search");
        op.field("query", query);
        let mut call = self.begin_call(&op, GuestExport::Search);

        if self.search_generation.load(Ordering::Acquire) > my_gen {
            drop(call);
            op.discard();
            return Ok(GadgetResponse::Results(vec![]));
        }

        let response = guest
            .call_search(&mut *call, query, matched_prefix)
            .map_err(|trap| call.trapped(&op, "call the gadget's search()", trap));
        drop(call);
        match response {
            Ok(response) => {
                op.discard();
                Ok(response.into())
            }
            Err(error) => {
                op.fail(
                    format!("{} failed to answer a search", self.gadget_name()),
                    &error,
                );
                Err(error)
            }
        }
    }

    /// Call the guest's `execute` export with the command of the
    /// triggered action, exactly as the guest returned it.
    pub fn execute(&self, command: &str) -> anyhow::Result<crate::commands::types::NativeOutcome> {
        let Some(guest) = &self.exports.search else {
            return Err(missing_export("search"));
        };
        let op = self.console.op("gadget.execute");
        op.field("command", command);
        let mut call = self.begin_call(&op, GuestExport::Execute);

        let result = guest
            .call_execute(&mut *call, command)
            .map_err(|trap| call.trapped(&op, "call the gadget's execute()", trap));
        drop(call);

        let outcome = match result {
            Ok(Ok(effects)) => Ok(crate::wasm::bindings::outcome_of(effects, &self.console)),
            Ok(Err(msg)) => Err(anyhow::anyhow!("gadget execute() returned error: {msg}")),
            Err(error) => Err(error),
        };
        match &outcome {
            Ok(_) => op.finish(format!("{} ran a command", self.gadget_name())),
            Err(error) => op.fail(
                format!("{} could not run a command", self.gadget_name()),
                error,
            ),
        }
        outcome
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the bridge uses it once the host routes through gadget-events"
    )
)]
/// The WIT form of a queued event.
fn wit_event(event: &Event) -> wit_events::GadgetEvent {
    use crate::wasm::bindings::torchsnap::gadget::ui_types::SettingChange;
    match event {
        Event::Action(command) => wit_events::GadgetEvent::Action(command.clone()),
        Event::SettingsAction(item) => wit_events::GadgetEvent::SettingsAction(item.clone()),
        Event::Setting { key, value } => wit_events::GadgetEvent::SettingChanged(SettingChange {
            key: key.clone(),
            value: value.clone(),
        }),
        Event::Shortcut(id) => wit_events::GadgetEvent::Shortcut(id.clone()),
        Event::Scheduled(id) => wit_events::GadgetEvent::Scheduled(id.clone()),
        Event::Completed(id) => wit_events::GadgetEvent::Completed(*id),
        Event::Tick(key) => wit_events::GadgetEvent::Tick(key.clone()),
    }
}

// =========================================================
// Enable failures
// =========================================================

/// The guest's `enable()` returned `Err(message)`: Settings show the
/// gadget's message as it wrote it.
fn guest_returned_error(message: String) -> anyhow::Error {
    anyhow::Error::new(GadgetMessage(message)).context("gadget enable() returned error")
}

/// A guest call that failed inside wasmtime: a trap in the guest, an error
/// from a host import, or a value that did not lower or lift. Wasmtime
/// poisons the store on every such failure, so the instance cannot be
/// entered again. A gadget's own `Err(string)` answer is not one.
///
/// `Display` is the one line the launcher footer and the copied details
/// show: the step and the root cause. The wasm backtrace of a trap is the
/// outermost layer of the wasmtime error and spans several lines, so the
/// whole error hangs off [`GuestCallFailed::cause`] and not off `source()`,
/// which anyhow's `{:#}` would print.
#[derive(Debug, thiserror::Error)]
#[error("{step}: {root_cause}")]
pub struct GuestCallFailed {
    step: &'static str,
    root_cause: String,
    trap: Option<wasmtime::Trap>,
    cause: anyhow::Error,
}

impl GuestCallFailed {
    /// The wasm trap behind the failure; `None` when the failure came from
    /// a host import or from lowering or lifting a value.
    pub fn trap(&self) -> Option<wasmtime::Trap> {
        self.trap
    }

    /// The wasmtime error as it came out of the call, backtrace included.
    pub fn cause(&self) -> &anyhow::Error {
        &self.cause
    }
}

/// Whether `error` is a failed guest call, whatever context was added
/// to it on the way up.
pub fn is_guest_call_failure(error: &anyhow::Error) -> bool {
    error.chain().any(|link| link.is::<GuestCallFailed>())
}

/// Turn the error of a failed guest call into a [`GuestCallFailed`]. Its
/// `Display` is `step` and the root cause, one line for the launcher
/// footer and the copied details. The whole chain, backtrace included,
/// also goes to the call's console record as the field `trap`.
#[cfg(test)]
fn trapped(op: &Operation, step: &'static str, trap: wasmtime::Error) -> anyhow::Error {
    trapped_because(op, step, trap, None)
}

/// [`trapped`] with the bound the call hit as the root cause, when it hit
/// one.
fn trapped_because(
    op: &Operation,
    step: &'static str,
    trap: wasmtime::Error,
    bound: Option<String>,
) -> anyhow::Error {
    let root_cause = bound.unwrap_or_else(|| trap.root_cause().to_string());
    let wasm_trap = trap.downcast_ref::<wasmtime::Trap>().copied();
    let cause = into_anyhow(trap);
    op.field("trap", format!("{cause:#}"));
    anyhow::Error::new(GuestCallFailed {
        step,
        root_cause,
        trap: wasm_trap,
        cause,
    })
}

/// The guest's `enable()` trapped, for example on a guest panic.
/// The outermost layer of a trap is the multi-line wasm backtrace, so
/// Settings show the root cause, the trap itself. The converted error
/// keeps the chain.
#[cfg(test)]
fn guest_trapped(error: wasmtime::Error) -> anyhow::Error {
    guest_trapped_because(error, None)
}

/// [`guest_trapped`] with the bound the call hit as the root cause, when
/// it hit one.
fn guest_trapped_because(error: wasmtime::Error, bound: Option<String>) -> anyhow::Error {
    let root_cause = bound.unwrap_or_else(|| error.root_cause().to_string());
    into_anyhow(error)
        .context(GadgetMessage(root_cause))
        .context("call the gadget's enable()")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_returned_error_carries_the_gadgets_own_message() {
        let error = guest_returned_error("Amphetamine is not installed".into());

        assert_eq!(
            error.downcast_ref::<GadgetMessage>().map(|m| m.0.as_str()),
            Some("Amphetamine is not installed")
        );
        assert_eq!(
            format!("{error:#}"),
            "gadget enable() returned error: Amphetamine is not installed"
        );
    }

    #[test]
    fn a_trapped_call_keeps_step_and_cause_on_one_line_and_logs_the_chain() {
        let collector = crate::console::Collector::new(true);
        let op = collector.log().op("gadget.search");
        let trap = wasmtime::Error::msg("wasm trap: out of bounds")
            .context("error while executing at wasm backtrace:\n    0: 0x1f2 - search");

        let error = trapped(&op, "call the gadget's search()", trap);
        op.finish("done");

        assert_eq!(
            format!("{error:#}"),
            "call the gadget's search(): wasm trap: out of bounds"
        );
        let record = collector.records().pop().expect("the operation ends");
        let logged = record
            .fields
            .iter()
            .find(|(key, _)| key == "trap")
            .map(|(_, value)| value.to_string())
            .expect("the record carries the trap");
        assert!(
            logged.contains("wasm backtrace") && logged.contains("out of bounds"),
            "{logged}"
        );
    }

    #[test]
    fn a_trap_carries_its_root_cause_and_keeps_the_whole_chain() {
        let trap = wasmtime::Error::msg("wasm trap: wasm `unreachable` instruction executed")
            .context("error while executing at wasm backtrace:\n    0: 0x1f2 - enable");

        let error = guest_trapped(trap);

        assert_eq!(
            error.downcast_ref::<GadgetMessage>().map(|m| m.0.as_str()),
            Some("wasm trap: wasm `unreachable` instruction executed")
        );
        let chain = format!("{error:#}");
        assert!(chain.starts_with("call the gadget's enable(): "), "{chain}");
        assert!(chain.contains("wasm backtrace"), "{chain}");
        assert!(
            chain.contains("`unreachable` instruction executed"),
            "{chain}"
        );
    }

    /// What wasmtime returns for a guest that hit `unreachable`: the trap
    /// under a multi-line backtrace.
    fn unreachable_trap() -> wasmtime::Error {
        wasmtime::Error::new(wasmtime::Trap::UnreachableCodeReached)
            .context("error while executing at wasm backtrace:\n    0: 0x1f2 - search")
    }

    #[test]
    fn a_failed_call_keeps_a_typed_error_with_the_trap() {
        let collector = crate::console::Collector::new(true);
        let op = collector.log().op("gadget.search");

        let error = trapped(&op, "call the gadget's search()", unreachable_trap());
        op.finish("done");

        let failed = error
            .chain()
            .find_map(|link| link.downcast_ref::<GuestCallFailed>())
            .expect("the error carries the typed failure");
        assert_eq!(failed.trap(), Some(wasmtime::Trap::UnreachableCodeReached));
        assert!(
            format!("{:#}", failed.cause()).contains("wasm backtrace"),
            "the cause keeps the backtrace"
        );
        assert_eq!(
            format!("{error:#}"),
            "call the gadget's search(): wasm trap: wasm `unreachable` instruction executed",
            "the footer line stays one line"
        );
    }

    #[test]
    fn a_failure_of_a_host_import_is_a_guest_call_failure_without_a_trap() {
        let collector = crate::console::Collector::new(true);
        let op = collector.log().op("gadget.search");

        let error = trapped(
            &op,
            "call the gadget's search()",
            wasmtime::Error::msg("the sql handle is gone"),
        );
        op.finish("done");

        assert!(is_guest_call_failure(&error));
        let failed = error
            .chain()
            .find_map(|link| link.downcast_ref::<GuestCallFailed>())
            .expect("the error carries the typed failure");
        assert_eq!(failed.trap(), None);
    }

    #[test]
    fn a_plain_error_is_no_guest_call_failure() {
        assert!(!is_guest_call_failure(&anyhow::anyhow!(
            "gadget execute() returned error: nope"
        )));
    }
}
