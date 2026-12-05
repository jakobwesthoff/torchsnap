// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WasmGadgetInstance — one per loaded gadget
//
// Wraps the wasmtime `Store<GadgetState>` plus the typed
// `bindings::Gadget` and the gadget's console handle. Per-call
// guest dispatch (enable / disable / search / describe / update /
// stats) lives here.
//
// Caps are injected at construction via `instantiate()`.
// `clear_caps` handles lifecycle cleanup at disable time.
// =========================================================

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wasmtime::Store;

use crate::console::{Level, Log, Operation};
use crate::gadgets::GadgetMessage;
use crate::wasm::published_catalog::PublishedCatalog;

use super::epoch::{AbortSignal, CallTiming, RunningCall};
use super::exports::{GadgetExports, missing_export};
use super::into_anyhow;
use super::lane::{Event, Queued, call_stamp};
use super::limits::{CallClass, GuestExport};
use super::requests::{RequestAccess, RequestOwner, RequestTable};
use super::slow::{Ended, SlowCallReport};
use super::state::GadgetState;
use crate::gadget_status::HostNoteKind;
use crate::views::{HostView, OpenView, QueuedEvent, SessionId, UiEvent, UiQueued};
use crate::wasm::bindings::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::wasm::bindings::exports::torchsnap::gadget::query as wit_query;
use crate::wasm::bindings::exports::torchsnap::gadget::ui as wit_ui;
use crate::wasm::bindings::torchsnap::gadget::ui_types;
use std::sync::PoisonError;

/// A loaded WASM gadget instance.
///
/// Wraps the wasmtime Store and typed Gadget bindings. All
/// guest calls go through the Mutex-protected Store to
/// satisfy `Send + Sync` requirements.
///
/// `newest_search` powers a per-instance "latest-wins"
/// elision pattern around the store mutex. WASM components
/// are single-threaded by spec, so search calls serialize on
/// `store.lock()`. When a guest's host import blocks for
/// seconds (e.g. `website-metadata::lookup` in `Blocking`
/// mode), every later keystroke's search call queues on
/// the mutex behind it. Without elision, FIFO drains every
/// queued call after the slow one releases, wasting compute
/// on results the launcher would discard by generation
/// anyway and delaying the user's current query's call
/// behind a chain of stale ones. Each `query.answer` call that
/// carries the host's order records it when it is the
/// newest, and looks again after acquiring the mutex; a call
/// that is older in host order than one already recorded
/// returns without running and answers nothing. The order is
/// the host's, not the order calls reach the instance, so a
/// stale call that arrives late is the one skipped.
pub struct WasmGadgetInstance {
    pub(crate) store: Mutex<Store<GadgetState>>,
    pub(crate) exports: GadgetExports,
    pub(crate) console: Log,
    /// The newest search call in host order this instance was asked,
    /// as its generation and its sequence inside that generation. A pair
    /// cannot be raised atomically, so a lock holds it.
    newest_search: Mutex<Option<(crate::entry_store::SearchGeneration, u64)>>,
    /// Runs once a search has compared its order with the newest one,
    /// before it waits for the store, so a test can line two searches up
    /// without sleeping.
    #[cfg(test)]
    pub(crate) search_registered: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    /// Sets the time limit of every guest call.
    timing: Arc<CallTiming>,
    /// Where the instance's slow calls are reported.
    slow_report: Arc<SlowReport>,
    /// Ends the running call at its next epoch look.
    abort: Arc<AbortSignal>,
    /// The guest calls that hold the store right now, whichever thread
    /// made them.
    calls: Arc<RunningCalls>,
    /// The entries the instance published. The import writes through
    /// the store's clone; the bridge hands this one to its slot, where the
    /// catalog search reads it without the store lock.
    published: Arc<PublishedCatalog>,
}

/// How many guest calls of one instance run, with a way to wait for none.
#[derive(Default)]
struct RunningCalls {
    count: Mutex<usize>,
    none: std::sync::Condvar,
    /// When the call that holds the store took it. Calls of one instance
    /// hold the store one at a time, so there is at most one.
    holding_since: Mutex<Option<Instant>>,
    /// Runs each time the last running call ends, outside the count's lock.
    on_idle: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// Counts one guest call while it lives.
struct CountedCall(Arc<RunningCalls>);

impl CountedCall {
    fn new(calls: &Arc<RunningCalls>) -> Self {
        *calls.count.lock().expect("call count not poisoned") += 1;
        Self(Arc::clone(calls))
    }
}

impl Drop for CountedCall {
    fn drop(&mut self) {
        let idle = {
            let mut count = self.0.count.lock().expect("call count not poisoned");
            *count -= 1;
            *count == 0
        };
        if !idle {
            return;
        }
        self.0.none.notify_all();
        if let Some(on_idle) = self.0.on_idle.get() {
            // The hook calls into the host. A panic in it must not end a
            // thread the call was made on, nor panic in a drop that runs
            // while a trap unwinds.
            crate::best_effort::discard(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::panics::recovering(on_idle)
                })),
                "a panic of the hook is recorded by the panic hook",
            );
        }
    }
}

impl WasmGadgetInstance {
    /// Build a `WasmGadgetInstance` from the parts produced
    /// by `WasmRuntime::instantiate`. Crate-private — the
    /// only legitimate caller is the engine.
    pub(crate) fn from_parts(
        mut store: Store<GadgetState>,
        exports: GadgetExports,
        console: Log,
        timing: Arc<CallTiming>,
    ) -> Self {
        let abort = store.data_mut().budget.abort_handle();
        let published = Arc::new(PublishedCatalog::new(console.clone()));
        let slow_report = Arc::new(SlowReport::new(console.clone()));
        store.data_mut().published = Some(Arc::clone(&published));
        Self {
            store: Mutex::new(store),
            exports,
            console,
            newest_search: Mutex::new(None),
            #[cfg(test)]
            search_registered: Mutex::new(None),
            slow_report,
            timing,
            abort,
            calls: Arc::default(),
            published,
        }
    }

    /// The entries the instance published last.
    pub(crate) fn published(&self) -> &Arc<PublishedCatalog> {
        &self.published
    }

    /// Waits up to `limit` until no guest call of this instance runs.
    /// Returns whether none does.
    pub(crate) fn wait_no_calls(&self, limit: Duration) -> bool {
        let count = self.calls.count.lock().expect("call count not poisoned");
        let (_count, timed_out) = self
            .calls
            .none
            .wait_timeout_while(count, limit, |running| *running > 0)
            .expect("call count not poisoned");
        !timed_out.timed_out()
    }

    /// Whether a guest call of this instance runs now.
    pub(crate) fn has_running_calls(&self) -> bool {
        *self.calls.count.lock().expect("call count not poisoned") > 0
    }

    /// Runs `on_idle` each time the last running call of the instance ends.
    /// Set once, by the bridge when it builds the instance.
    pub(crate) fn set_on_idle(&self, on_idle: impl Fn() + Send + Sync + 'static) {
        crate::best_effort::discard(
            self.calls.on_idle.set(Box::new(on_idle)),
            "the bridge sets the hook once per instance",
        );
    }

    /// Reports the instance's slow calls on the gadget's card.
    pub(crate) fn set_host_notes(&self, notes: crate::gadget_status::HostNotes) {
        self.slow_report.set_host_notes(notes);
    }

    /// The instance left its slot; see [`SlowReport::retire`].
    pub(crate) fn retire_slow_report(&self, resolved: &str) {
        self.slow_report.retire(resolved);
    }

    /// How long the guest call that holds the store has held it, `None`
    /// while no call does. The wait for the store is not counted.
    pub(crate) fn running_for(&self) -> Option<Duration> {
        self.calls
            .holding_since
            .lock()
            .expect("call start not poisoned")
            .map(|since| since.elapsed())
    }

    /// Whether `abort` was called.
    pub(crate) fn is_aborted(&self) -> bool {
        self.abort.is_set()
    }

    /// Ends the call that runs now, and every later one, at the next look of
    /// the epoch callback: the gadget is being turned off and its store is
    /// not used again.
    pub(crate) fn abort(&self) {
        self.abort.set();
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

    /// Install this instance's connection to the gadget's database. Called
    /// by the bridge at `enable()`, before the guest's own `enable()`.
    pub(crate) fn set_sql_storage(&self, storage: crate::storage::GuestDatabase) {
        self.with_state_mut(|state| state.sql_storage = Some(std::sync::Arc::new(storage)));
    }

    /// Clean up WASM-specific lifecycle state when the instance ends:
    /// a disable, a crash or a failed start. Drains SQL handle reps from
    /// the resource table, clears the gadget source, rolls back an SQL
    /// transaction the guest left open and closes the instance's
    /// connection to its database.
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

            // The store lock is held, so no call of this instance runs, and
            // the guest reaches its database only from inside a call. A
            // transaction still open here was begun by a call that trapped
            // or was stopped before its `COMMIT`, and no later call of this
            // instance will end it. The handles above held the only other
            // references to the connection, so taking it out closes it.
            if let Some(storage) = state.sql_storage.take() {
                match storage.rollback_open_transaction() {
                    Ok(false) => {}
                    Ok(true) => crate::record!(
                        state.console,
                        Warn,
                        "gadget.cap.sql";
                        "Rolled back the SQL transaction the gadget left open"
                    ),
                    Err(error) => crate::record!(
                        state.console,
                        Warn,
                        "gadget.cap.sql";
                        "Could not roll back the SQL transaction the gadget left open: {error:#}"
                    ),
                }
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
// `enable`, `update`), the inner result is the gadget's
// success/error arm.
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
    /// Keeps the epoch ticking while the call runs, and watches it for its
    /// slow time.
    running: RunningCall,
    counted: CountedCall,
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
    fn trapped(
        &mut self,
        op: &Operation,
        step: &'static str,
        trap: wasmtime::Error,
    ) -> anyhow::Error {
        self.note_stop(&trap);
        let bound = self.bound_hit(&trap);
        trapped_because(op, step, trap, bound)
    }

    /// The error of a failed `enable()`, which Settings show to the user.
    fn guest_trapped(&mut self, error: wasmtime::Error) -> anyhow::Error {
        self.note_stop(&error);
        let bound = self.bound_hit(&error);
        guest_trapped_because(error, bound)
    }

    /// A call the host stopped is reported as stopped, not as ended.
    fn note_stop(&mut self, error: &wasmtime::Error) {
        if was_stopped(error) {
            self.running.stopped();
        }
    }

    fn bound_hit(&self, error: &wasmtime::Error) -> Option<String> {
        bound_hit(self.store.data(), &self.bounds, error)
    }
}

/// Whether the host stopped the call: its time limit, its ceiling, a cut,
/// a SQL statement given up at its deadline or an opener cut at the
/// ceiling all end the call with an interrupt.
pub(super) fn was_stopped(error: &wasmtime::Error) -> bool {
    matches!(
        error.downcast_ref::<wasmtime::Trap>(),
        Some(wasmtime::Trap::Interrupt)
    )
}

/// Which bound ended the call, when one did. A refused growth only counts
/// when it ended in an abort: a guest can survive one and fail for another
/// reason later in the call.
pub(super) fn bound_hit(
    state: &GadgetState,
    bounds: &CallBounds,
    error: &wasmtime::Error,
) -> Option<String> {
    if let Some(memory) = error.downcast_ref::<crate::storage::SqlMemoryBound>() {
        return Some(memory.to_string());
    }
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::Interrupt) if state.budget.aborted() => {
            Some("was stopped because the gadget was turned off".to_owned())
        }
        Some(wasmtime::Trap::Interrupt) if state.budget.rebuild_ran_out() => Some(format!(
            "an FTS5 rebuild ran longer than the {} a call has for rebuilds",
            describe_duration(state.budget.rebuild_total())
        )),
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
pub(super) fn describe_duration(duration: Duration) -> String {
    let millis = duration.as_millis();
    if millis.is_multiple_of(1000) {
        format!("{} s", millis / 1000)
    } else {
        format!("{millis} ms")
    }
}

// =========================================================
// Slow calls
// =========================================================

/// Reports the slow calls of one gadget instance: on the gadget's card
/// once the host handed over its notes, otherwise in its console.
pub(crate) struct SlowReport {
    console: Log,
    notes: std::sync::OnceLock<crate::gadget_status::HostNotes>,
    /// False once the instance left its slot. A call of an old instance
    /// that ends after a new one started must not touch the new one's note,
    /// and one that never ends must not keep a note on a gadget that is
    /// off. The lock is held across each note change, so a retire cannot
    /// slip between the check and the change.
    live: Mutex<bool>,
}

impl SlowReport {
    pub(crate) fn new(console: Log) -> Self {
        Self {
            console,
            notes: std::sync::OnceLock::new(),
            live: Mutex::new(true),
        }
    }

    /// Puts the reports on the gadget's card from now on.
    pub(crate) fn set_host_notes(&self, notes: crate::gadget_status::HostNotes) {
        crate::best_effort::discard(
            self.notes.set(notes),
            "the bridge hands the handle once per instance",
        );
    }

    /// The instance left its slot: no later report changes the card, and a
    /// note of a call that still runs goes, with `resolved` as the record.
    pub(crate) fn retire(&self, resolved: &str) {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        *live = false;
        if let Some(notes) = self.notes.get() {
            notes.clear(HostNoteKind::SlowCall, resolved);
        }
    }
}

/// What a person reads about a call that runs past its slow time.
fn slow_text(call: &str, slow_after: Duration, stop_at: Duration, rebuilds: Duration) -> String {
    let rebuild_time = if rebuilds.is_zero() {
        String::new()
    } else {
        format!(
            ", not counting up to {} for FTS5 rebuilds",
            describe_duration(rebuilds)
        )
    };
    format!(
        "Its {call} has run for more than {}. Searches skip the gadget until the call ends, \
         and Torchsnap turns the gadget off if the call runs longer than {}{rebuild_time}.",
        describe_duration(slow_after),
        describe_duration(stop_at)
    )
}

/// What a person reads once that call is over.
fn ended_text(call: &str, took: Duration, how: Ended) -> String {
    let seconds = took.as_secs_f64();
    match how {
        Ended::Returned => format!("Its {call} ended after {seconds:.1} s."),
        Ended::Stopped => format!("Its {call} was stopped after {seconds:.1} s."),
    }
}

impl SlowCallReport for SlowReport {
    fn slow(
        &self,
        call: &'static str,
        slow_after: Duration,
        stop_at: Duration,
        rebuilds: Duration,
    ) {
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if !*live {
            return;
        }
        let text = slow_text(call, slow_after, stop_at, rebuilds);
        match self.notes.get() {
            // The note writes its own warning record.
            Some(notes) => notes.set(HostNoteKind::SlowCall, text),
            None => crate::record!(
                self.console,
                Warn,
                "gadget.slow",
                call = call;
                "{text}"
            ),
        }
    }

    fn ended(&self, call: &'static str, took: Duration, how: Ended) {
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if !*live {
            return;
        }
        let text = ended_text(call, took, how);
        match self.notes.get() {
            Some(notes) => notes.clear(HostNoteKind::SlowCall, &text),
            None => crate::record!(
                self.console,
                Info,
                "gadget.slow",
                call = call;
                "{text}"
            ),
        }
    }
}

impl Drop for GuestCall<'_> {
    fn drop(&mut self) {
        // Cleared while the store is still held, so it never clears the
        // start of the next call, which can only take the store after this.
        *self
            .counted
            .0
            .holding_since
            .lock()
            .expect("call start not poisoned") = None;
        let state = self.store.data_mut();
        state.current_op = None;
        state.request_access = RequestAccess::NONE;
        state.current_export = None;
        state.current_owner = None;
        state.call_stamp = None;
        // The outcomes this call was told of and did not take go.
        if let Some(requests) = &state.requests {
            requests.end_call();
        }
    }
}

impl WasmGadgetInstance {
    /// Whether the component exports `gadget-events`, so the gadget scope
    /// can be called.
    pub(crate) fn exports_gadget_events(&self) -> bool {
        self.exports.gadget_events.is_some()
    }

    pub(crate) fn gadget_name(&self) -> &str {
        self.console.gadget().unwrap_or("gadget")
    }

    /// Take the store mutex for one guest call of `op`.
    ///
    /// The call's time limit starts here, once the mutex is held: the wait
    /// behind another call is not guest compute.
    fn begin_call(&self, op: &Operation, export: GuestExport) -> GuestCall<'_> {
        self.begin_call_as(op, export, export.class())
    }

    /// [`Self::begin_call`] under `class`, for a call whose export runs
    /// under another class in this place.
    fn begin_call_as(
        &self,
        op: &Operation,
        export: GuestExport,
        class: CallClass,
    ) -> GuestCall<'_> {
        let asked = Instant::now();
        let mut store = self.store.lock().expect("store not poisoned");
        *self
            .calls
            .holding_since
            .lock()
            .expect("call start not poisoned") = Some(Instant::now());
        let waited = asked.elapsed();
        if waited > REPORTED_WAIT {
            op.field("wait", waited);
        }
        store.data_mut().current_op = op.id();
        store.data_mut().limiter.reset_denied();
        store.data_mut().request_access = RequestAccess::of(export);
        store.data_mut().current_export = Some(export);
        store.data_mut().current_owner = match export {
            GuestExport::Enable | GuestExport::Search | GuestExport::GadgetEventsUpdate => {
                Some(RequestOwner::Gadget)
            }
            _ => None,
        };
        store.data_mut().call_stamp = None;
        let running = self.timing.begin(
            &mut store,
            class,
            export.label(),
            Arc::clone(&self.slow_report) as Arc<dyn SlowCallReport>,
        );
        let counted = CountedCall::new(&self.calls);
        GuestCall {
            store,
            running,
            counted,
            bounds: CallBounds {
                time_limit: self.timing.limits().limit(class),
                memory_bytes: self.timing.limits().memory_bytes,
            },
        }
    }
}

impl WasmGadgetInstance {
    /// The table the gadget's `requests` imports use. Set by the bridge
    /// once the instance is built.
    pub(crate) fn set_requests(&self, table: Arc<RequestTable>) {
        self.with_state_mut(|state| state.requests = Some(table));
    }

    /// Where the gadget's `ui-host.notify` goes. Set by the bridge once the
    /// lane is built.
    pub(crate) fn set_notify(&self, notify: super::state::Notify) {
        self.with_state_mut(|state| state.notify = Some(notify));
    }

    /// How long a caller waits for a `gadget-events` call to answer once it
    /// started, before its margin: the call's slow time, not its limit, so
    /// the caller is not held for as long as the call may run.
    pub(crate) fn answer_wait(&self) -> std::time::Duration {
        self.timing.limits().long_slow
    }

    /// Call the guest's `query.describe` export.
    pub(crate) fn describe(&self) -> anyhow::Result<wit_query::QueryInfo> {
        let guest = self
            .exports
            .query
            .as_ref()
            .ok_or_else(|| missing_export("query"))?;
        let op = self.console.op("gadget.describe");
        let mut call = self.begin_call(&op, GuestExport::QueryDescribe);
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
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsUpdate);
        // The completions are handed over now that the store is held: a
        // search that runs in between cannot end the call that was told. A
        // request that a cancel removed after the lane looked is not told.
        // The guest is called even when that leaves no event, as the call
        // still reports the subscriptions and the wishes the gadget has.
        let told: Vec<Queued> = match call.data().requests.clone() {
            Some(requests) => events
                .iter()
                .filter(|queued| match queued.event {
                    Event::Completed(id) => requests.deliver(id),
                    _ => true,
                })
                .cloned()
                .collect(),
            None => events.to_vec(),
        };
        op.field("events", told.len());
        call.data_mut().call_stamp = call_stamp(&told);
        let wit: Vec<wit_events::GadgetEvent> =
            told.iter().map(|queued| wit_event(&queued.event)).collect();
        let request = wit_events::UpdateRequest {
            events: wit,
            props: Vec::new(),
        };
        let result = guest
            .call_update(&mut *call, &request)
            .map_err(|trap| call.trapped(&op, "call the gadget's update()", trap));
        drop(call);
        match &result {
            Ok(Ok(_)) => op.finish_at(
                Level::Debug,
                format!("{} took {} events", self.gadget_name(), told.len()),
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

    /// Ask a test fixture to run one of its probes: `method` and `payload`
    /// travel as the action `<method>\n<payload>` in an `update` call, and
    /// the fixture answers `Ok` as one `show-message` effect and `Err` as
    /// the update's error arm. The outer `Result` is for traps.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub(crate) fn probe(
        &self,
        method: &str,
        payload: &str,
    ) -> anyhow::Result<Result<String, String>> {
        use crate::wasm::bindings::torchsnap::gadget::ui_types::Effect;
        let action = Queued {
            event: Event::Action(format!("{method}\n{payload}")),
            stamp: None,
        };
        Ok(self
            .update(&[action])?
            .map(|update| match update.effects.concat().as_slice() {
                [Effect::ShowMessage(reply)] => reply.clone(),
                other => panic!("the probe `{method}` answered {other:?}, not one show-message"),
            }))
    }

    /// Call the guest's `gadget-events.stats` export for a settings page
    /// item.
    #[allow(clippy::type_complexity)]
    pub(crate) fn stats(
        &self,
        item: &str,
    ) -> anyhow::Result<Result<crate::wasm::bindings::torchsnap::gadget::tree::Tree, String>> {
        let guest = self.gadget_events()?;
        let op = self.console.op("gadget.stats");
        op.field("item", item);
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsStats);
        let result = guest
            .call_stats(
                &mut *call,
                &wit_events::StatsRequest {
                    item: item.to_owned(),
                    props: Vec::new(),
                },
            )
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

    /// Call the guest's `ui.describe` export: the views the gadget has.
    pub(crate) fn ui_describe(
        &self,
    ) -> anyhow::Result<Vec<crate::wasm::bindings::torchsnap::gadget::ui_types::ViewInfo>> {
        let guest = self
            .exports
            .ui
            .as_ref()
            .ok_or_else(|| missing_export("ui"))?;
        let op = self.console.op("gadget.ui.describe");
        let mut call = self.begin_call(&op, GuestExport::UiDescribe);
        let result = guest
            .call_describe(&mut *call)
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.describe()", trap));
        drop(call);
        match &result {
            Ok(views) => op.finish_at(
                Level::Debug,
                format!("{} described {} views", self.gadget_name(), views.len()),
            ),
            Err(error) => op.fail(
                format!("{} could not describe its views", self.gadget_name()),
                error,
            ),
        }
        result
    }

    fn ui(&self) -> anyhow::Result<&wit_ui::Guest> {
        self.exports.ui.as_ref().ok_or_else(|| missing_export("ui"))
    }

    /// Call the guest's `ui.open` for session `id`. The outer `Result` is
    /// for traps; the inner one is the view's own answer.
    pub(crate) fn ui_open(
        &self,
        id: SessionId,
        request: &OpenView,
    ) -> anyhow::Result<Result<ui_types::ViewUpdate, String>> {
        let guest = self.ui()?;
        let op = self.console.op("gadget.ui.open");
        op.field("view", request.view.as_str());
        // The key the launcher remembered for the view, so the view's first
        // window centres on it.
        let collection = request
            .remembered
            .as_ref()
            .map(|key| ui_types::CollectionState {
                start: 0,
                count: torchsnap_gadget_ui::window::DEFAULT_COUNT,
                selected: Some(key.clone()),
                props: Vec::new(),
            });
        let wit = ui_types::OpenRequest {
            view: request.view.clone(),
            argument: request.argument.clone(),
            query: request.query.clone(),
            collection,
            props: Vec::new(),
        };
        let mut call = self.begin_call(&op, GuestExport::UiOpen);
        call.data_mut().current_owner = Some(RequestOwner::Session(id));
        // The requests the open starts inherit the stamp of the user's
        // interaction behind it, none for a rebuild.
        call.data_mut().call_stamp = request.stamp;
        let result = guest
            .call_open(&mut *call, id.0, &wit)
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.open()", trap));
        drop(call);
        self.finish_ui_op(op, "open a view", &result);
        result
    }

    /// Call the guest's `ui.update` for session `id` with its events.
    pub(crate) fn ui_update(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> anyhow::Result<Result<ui_types::ViewUpdate, String>> {
        let guest = self.ui()?;
        let op = self.console.op("gadget.ui.update");
        let state = host_state(host);
        let mut call = self.begin_call(&op, GuestExport::UiUpdate);
        call.data_mut().current_owner = Some(RequestOwner::Session(id));
        // The completions are handed over now that the store is held: a
        // request that a cancel removed after the lane looked is not told.
        let told: Vec<&UiQueued> = match call.data().requests.clone() {
            Some(requests) => events
                .iter()
                .filter(|queued| match queued.event {
                    QueuedEvent::Completed(request) => requests.deliver(request),
                    QueuedEvent::Ui(_) | QueuedEvent::TaskDone(_) => true,
                })
                .collect(),
            None => events.iter().collect(),
        };
        op.field("events", told.len());
        // The requests the call starts inherit the newest stamp among its
        // events, completions included.
        call.data_mut().call_stamp = told
            .iter()
            .filter_map(|queued| queued.stamp)
            .max_by_key(|stamp| stamp.value);
        let wit: Vec<ui_types::Event> = told
            .iter()
            .filter_map(|queued| {
                Some(match &queued.event {
                    QueuedEvent::Ui(UiEvent::Query(text)) => {
                        ui_types::Event::QueryChanged(text.clone())
                    }
                    QueuedEvent::Ui(UiEvent::Selected(key)) => {
                        ui_types::Event::SelectionChanged(key.clone())
                    }
                    QueuedEvent::Ui(UiEvent::Action(command)) => {
                        ui_types::Event::Action(command.clone())
                    }
                    QueuedEvent::Ui(UiEvent::Tick(key)) => ui_types::Event::Tick(key.clone()),
                    QueuedEvent::Ui(UiEvent::Setting { key, value }) => {
                        ui_types::Event::SettingChanged(ui_types::SettingChange {
                            key: key.clone(),
                            value: value.clone(),
                        })
                    }
                    QueuedEvent::Ui(UiEvent::Message(text)) => {
                        ui_types::Event::Message(text.clone())
                    }
                    QueuedEvent::Completed(request) => ui_types::Event::Completed(*request),
                    // A task of a native view: a guest has none.
                    QueuedEvent::TaskDone(_) => return None,
                })
            })
            .collect();
        let result = guest
            .call_update(&mut *call, id.0, &wit, &state)
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.update()", trap));
        drop(call);
        self.finish_ui_op(op, "update a view", &result);
        result
    }

    /// Call the guest's `ui.close` for session `id`.
    /// A close the lane runs for a view the user closed is a view call;
    /// one a turn-off owes runs under `CallClass::Teardown`.
    pub(crate) fn ui_close(&self, id: SessionId, class: CallClass) -> anyhow::Result<()> {
        let guest = self.ui()?;
        let op = self.console.op("gadget.ui.close");
        let mut call = self.begin_call_as(&op, GuestExport::UiClose, class);
        let result = guest
            .call_close(
                &mut *call,
                id.0,
                &crate::wasm::bindings::torchsnap::gadget::ui_types::CloseInfo {
                    props: Vec::new(),
                },
            )
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.close()", trap));
        drop(call);
        let name = self.gadget_name();
        match &result {
            Ok(()) => op.finish_at(Level::Debug, format!("{name} closed a view")),
            Err(error) => op.fail(format!("{name} could not close a view"), error),
        }
        result
    }

    fn finish_ui_op(
        &self,
        op: Operation,
        what: &str,
        result: &anyhow::Result<Result<ui_types::ViewUpdate, String>>,
    ) {
        let name = self.gadget_name();
        match result {
            Ok(Ok(_)) => op.finish_at(Level::Debug, format!("{name} answered: {what}")),
            Ok(Err(message)) => op.fail(format!("{name} could not {what}"), message),
            Err(error) => op.fail(format!("{name} could not {what}"), error),
        }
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

    /// Call the guest's `search` export and convert to native types.
    ///
    /// Implements the latest-wins elision described on
    /// [`WasmGadgetInstance`]: a call that carries the host's
    /// order records it when it is the newest, and looks again
    /// after acquiring the store mutex. A call that is older in
    /// host order than one recorded (overtaken during the wait,
    /// typical when a previous call is mid-way through a long
    /// blocking host import, or a stale call that arrives late)
    /// does not run and the answer is `None`: the gadget was not
    /// asked, so its rows and its inline view stay as they are.
    /// An empty answer would read as "no inline view now" and
    /// take back the view on screen. The launcher's per-search
    /// generation check would discard the stale result anyway,
    /// and running it would hold up the current query.
    /// [`SearchOrder::Latest`](crate::entry_store::SearchOrder)
    /// is neither recorded nor skipped.
    ///
    /// A search runs per keystroke in every gadget, so a call that
    /// succeeds writes no record of its own: the search layer writes
    /// one for the whole search. A failure writes one.
    ///
    /// The flag says that the gadget wants to be called again without a
    /// user event, because tasks it started were still ready.
    pub(crate) fn search(
        &self,
        query: &str,
        matched_prefix: Option<&str>,
        order: crate::entry_store::SearchOrder,
    ) -> anyhow::Result<Option<(crate::wasm::ui_tree::SearchAnswer, bool)>> {
        use crate::entry_store::SearchOrder;
        use crate::wasm::ui_tree::SearchAnswer;

        // A component without the export offers nothing, so an empty answer
        // takes nothing back.
        let Some(guest) = &self.exports.query else {
            return Ok(Some((SearchAnswer::default(), false)));
        };

        let key = match order {
            SearchOrder::Latest => None,
            SearchOrder::Host {
                generation,
                sequence,
            } => Some((generation, sequence)),
        };
        let newest = || {
            self.newest_search
                .lock()
                .expect("newest search not poisoned")
        };
        let overtaken = || key.is_some_and(|key| newest().is_some_and(|newest| newest > key));

        // A call already older than one recorded is skipped without waiting
        // for the store; any other call with an order is the newest now.
        let skip_now = overtaken();
        if !skip_now && let Some(key) = key {
            let mut newest = newest();
            *newest = (*newest).max(Some(key));
        }

        #[cfg(test)]
        if let Some(hook) = &*self.search_registered.lock().expect("not poisoned") {
            hook();
        }

        if skip_now {
            return Ok(None);
        }

        let op = self.console.op("gadget.search");
        op.field("query", query);
        let mut call = self.begin_call(&op, GuestExport::Search);

        if overtaken() {
            drop(call);
            op.discard();
            return Ok(None);
        }

        let response = guest
            .call_answer(
                &mut *call,
                &wit_query::QueryRequest {
                    query: query.to_owned(),
                    matched_prefix: matched_prefix.map(str::to_owned),
                    props: Vec::new(),
                },
            )
            .map_err(|trap| call.trapped(&op, "call the gadget's query.answer()", trap));
        drop(call);
        match response {
            Ok(response) => {
                op.discard();
                Ok(Some(crate::wasm::bindings::lift_search_response(response)))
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
}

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

/// `trapped` with the bound the call hit as the root cause, when it hit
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

/// `guest_trapped` with the bound the call hit as the root cause, when
/// it hit one.
fn guest_trapped_because(error: wasmtime::Error, bound: Option<String>) -> anyhow::Error {
    let root_cause = bound.unwrap_or_else(|| error.root_cause().to_string());
    into_anyhow(error)
        .context(GadgetMessage(root_cause))
        .context("call the gadget's enable()")
}

/// What the host tells a view's update, in the WIT's terms: the window
/// with the items on screen as props, and the image keys it did not keep.
fn host_state(host: &HostView) -> ui_types::HostState {
    use crate::wasm::bindings::torchsnap::gadget::tree::{Prop, Value};
    let int = |name: &str, value: u32| Prop {
        name: name.to_owned(),
        value: Value::Int(i64::from(value)),
    };
    let collection = host
        .window
        .as_ref()
        .map(|window| ui_types::CollectionState {
            start: window.start,
            count: window.count,
            selected: window.selected.clone(),
            props: vec![
                int("visible-start", window.visible.start),
                int(
                    "visible-count",
                    window.visible.end.saturating_sub(window.visible.start),
                ),
            ],
        });
    let mut props = Vec::new();
    if !host.images_missing.is_empty() {
        props.push(Prop {
            name: "images-missing".to_owned(),
            value: Value::Texts(host.images_missing.clone()),
        });
    }
    ui_types::HostState {
        resend: host.resend,
        collection,
        props,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- slow-call reports and the gadget's card --------------

    use crate::gadget_status::{HostNoteKind, HostNotes, ProblemNotes};

    /// A report whose notes reach `notes` for the gadget "slowpoke".
    fn report_on(notes: &Arc<ProblemNotes>) -> (SlowReport, crate::console::Collector) {
        let collector = crate::console::Collector::new(true);
        let report = SlowReport::new(collector.log());
        report.set_host_notes(HostNotes::new(
            "slowpoke",
            Arc::clone(notes),
            collector.log(),
        ));
        (report, collector)
    }

    fn slow_note(notes: &ProblemNotes) -> Option<String> {
        notes
            .host_notes()
            .get("slowpoke")
            .and_then(|kept| kept.iter().find(|note| note.kind == HostNoteKind::SlowCall))
            .map(|note| note.text.clone())
    }

    #[test]
    fn a_slow_call_puts_a_note_on_the_card_and_its_end_clears_it() {
        let notes = Arc::new(ProblemNotes::default());
        let (report, _collector) = report_on(&notes);

        report.slow(
            "search",
            Duration::from_secs(2),
            Duration::from_secs(60),
            Duration::ZERO,
        );
        let shown = slow_note(&notes).expect("the card shows the slow call");
        report.ended("search", Duration::from_millis(3_400), Ended::Returned);

        assert!(
            shown.starts_with("Its search has run for more than 2 s."),
            "{shown}"
        );
        assert_eq!(slow_note(&notes), None, "the call is over");
    }

    #[test]
    fn a_slow_call_that_may_rebuild_says_that_rebuilds_are_not_counted_in_its_limit() {
        let notes = Arc::new(ProblemNotes::default());
        let (report, _collector) = report_on(&notes);
        let limit = Duration::from_secs(120);

        report.slow("update", Duration::from_secs(10), limit, Duration::ZERO);
        let without = slow_note(&notes).expect("the card shows the slow call");
        report.ended("update", Duration::from_secs(11), Ended::Returned);
        report.slow(
            "update",
            Duration::from_secs(10),
            limit,
            Duration::from_secs(300),
        );
        let with = slow_note(&notes).expect("the card shows the slow call");

        assert!(!without.contains("rebuild"), "{without}");
        assert!(
            with.contains("longer than 120 s, not counting up to 300 s for FTS5 rebuilds."),
            "{with}"
        );
    }

    // ---- what a call that was stopped says ---------------------

    fn stopped() -> wasmtime::Error {
        wasmtime::Trap::Interrupt.into()
    }

    fn bounds_of_a_quick_call() -> CallBounds {
        CallBounds {
            time_limit: Duration::from_secs(60),
            memory_bytes: 256 * 1024 * 1024,
        }
    }

    /// A state in a quick call (60 s, 30 s allowance) that may rebuild for
    /// 300 s.
    fn state_in_a_call_that_may_rebuild() -> GadgetState {
        let mut state = GadgetState::default_for_test();
        state.budget.start(
            Instant::now(),
            Duration::from_secs(60),
            Duration::from_secs(30),
        );
        state.budget.allow_rebuilds(Duration::from_secs(300));
        state
    }

    #[test]
    fn a_call_stopped_in_a_rebuild_that_used_up_its_time_names_the_rebuild_time() {
        let mut state = state_in_a_call_that_may_rebuild();
        state.budget.mark_rebuild_ran_out();

        let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

        assert_eq!(
            hit.as_deref(),
            Some("an FTS5 rebuild ran longer than the 300 s a call has for rebuilds")
        );
    }

    #[test]
    fn a_turn_off_in_a_rebuild_is_still_a_turn_off() {
        let mut state = state_in_a_call_that_may_rebuild();
        state.budget.mark_rebuild_ran_out();
        state.budget.abort_handle().set();

        let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

        assert_eq!(
            hit.as_deref(),
            Some("was stopped because the gadget was turned off")
        );
    }

    #[test]
    fn a_call_at_its_ceiling_after_a_rebuild_names_the_ceiling_without_the_rebuild_time() {
        let mut state = state_in_a_call_that_may_rebuild();
        state.budget.rebuild_ran(Duration::from_secs(100));
        state.budget.mark_ceiling_reached();

        let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

        assert_eq!(
            hit.as_deref(),
            Some("ran longer than 90 s in all, time in calls to the host included")
        );
    }

    #[test]
    fn a_rebuild_that_used_up_its_time_wins_over_a_ceiling_mark() {
        let mut state = state_in_a_call_that_may_rebuild();
        state.budget.mark_rebuild_ran_out();
        state.budget.mark_ceiling_reached();

        let hit = bound_hit(&state, &bounds_of_a_quick_call(), &stopped());

        assert!(
            hit.as_deref()
                .is_some_and(|hit| hit.starts_with("an FTS5 rebuild ran longer")),
            "{hit:?}"
        );
    }

    #[test]
    fn a_retired_report_takes_the_note_of_a_call_that_never_ends() {
        let notes = Arc::new(ProblemNotes::default());
        let (report, _collector) = report_on(&notes);
        report.slow(
            "update",
            Duration::from_secs(10),
            Duration::from_secs(120),
            Duration::ZERO,
        );

        report.retire("The gadget was turned off.");

        assert_eq!(slow_note(&notes), None);
    }

    #[test]
    fn an_old_instance_end_does_not_touch_the_new_instance_note() {
        let notes = Arc::new(ProblemNotes::default());
        let (old, _old_records) = report_on(&notes);
        let (new, _new_records) = report_on(&notes);
        old.slow(
            "update",
            Duration::from_secs(10),
            Duration::from_secs(120),
            Duration::ZERO,
        );
        old.retire("The gadget was turned off.");

        new.slow(
            "search",
            Duration::from_secs(2),
            Duration::from_secs(60),
            Duration::ZERO,
        );
        old.ended("update", Duration::from_secs(30), Ended::Returned);
        old.slow(
            "update",
            Duration::from_secs(10),
            Duration::from_secs(120),
            Duration::ZERO,
        );

        let shown = slow_note(&notes).expect("the new instance's note stays");
        assert!(shown.starts_with("Its search"), "{shown}");
    }

    #[test]
    fn without_notes_a_slow_call_is_recorded_in_the_console_only() {
        let collector = crate::console::Collector::new(true);
        let report = SlowReport::new(collector.log());

        report.slow(
            "search",
            Duration::from_secs(2),
            Duration::from_secs(60),
            Duration::ZERO,
        );
        report.ended("search", Duration::from_millis(2_500), Ended::Stopped);

        let messages: Vec<String> = collector
            .records()
            .into_iter()
            .filter(|record| record.target == "gadget.slow")
            .map(|record| record.message.clone())
            .collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert_eq!(messages[1], "Its search was stopped after 2.5 s.");
    }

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

        let error = trapped(&op, "call the gadget's query.answer()", trap);
        op.finish("done");

        assert_eq!(
            format!("{error:#}"),
            "call the gadget's query.answer(): wasm trap: out of bounds"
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

        let error = trapped(&op, "call the gadget's query.answer()", unreachable_trap());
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
            "call the gadget's query.answer(): wasm trap: wasm `unreachable` instruction executed",
            "the footer line stays one line"
        );
    }

    #[test]
    fn a_failure_of_a_host_import_is_a_guest_call_failure_without_a_trap() {
        let collector = crate::console::Collector::new(true);
        let op = collector.log().op("gadget.search");

        let error = trapped(
            &op,
            "call the gadget's query.answer()",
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

    // ---- the lifetime of a counted call ------------------------

    #[test]
    fn the_idle_hook_runs_when_the_last_of_two_overlapping_calls_ends() {
        let calls = Arc::new(RunningCalls::default());
        let idle = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_idle = Arc::clone(&idle);
        let set = calls.on_idle.set(Box::new(move || {
            hook_idle.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }));
        assert!(set.is_ok(), "no hook was set before");
        let first = CountedCall::new(&calls);
        let second = CountedCall::new(&calls);

        drop(first);

        assert_eq!(*calls.count.lock().unwrap(), 1);
        assert_eq!(
            idle.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "a call still runs"
        );
        drop(second);
        assert_eq!(*calls.count.lock().unwrap(), 0);
        assert_eq!(idle.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    // ---- what the host tells a view's update -------------------

    #[test]
    fn the_images_the_host_did_not_keep_ride_on_the_host_state_as_a_prop() {
        use crate::wasm::bindings::torchsnap::gadget::tree::Value;
        let host = HostView {
            images_missing: vec!["a".to_owned(), "b".to_owned()],
            ..HostView::default()
        };

        let state = host_state(&host);

        assert_eq!(state.props.len(), 1);
        assert_eq!(state.props[0].name, "images-missing");
        assert!(matches!(
            &state.props[0].value,
            Value::Texts(keys) if keys == &["a".to_owned(), "b".to_owned()]
        ));
    }

    #[test]
    fn a_view_with_all_its_images_has_no_images_missing_prop() {
        let state = host_state(&HostView::default());

        assert!(state.props.is_empty());
        assert!(!state.resend);
        assert!(state.collection.is_none());
    }

    // ---- view calls through built fixtures ---------------------

    use crate::wasm::logging::channel::LogContext;
    use crate::wasm::runtime::WasmRuntime;

    const MINIMAL: &[u8] =
        include_bytes!("../../../tests/fixtures/minimal-gadget/minimal_gadget.wasm");
    const TRAPPING_EXECUTE: &[u8] = include_bytes!(
        "../../../tests/fixtures/trapping-execute-gadget/trapping_execute_gadget.wasm"
    );
    const VIEWS: &[u8] = include_bytes!("../../../tests/fixtures/views-gadget/views_gadget.wasm");

    /// An enabled instance of `wasm` and the console its records go to.
    fn enabled(
        wasm: &[u8],
    ) -> (
        Arc<WasmRuntime>,
        WasmGadgetInstance,
        crate::console::Collector,
    ) {
        let runtime = WasmRuntime::new().expect("runtime construction succeeds");
        let component = runtime.compile(wasm).expect("compile the fixture");
        let state = GadgetState::default_for_test();
        let (context, collector) = LogContext::test_context_collecting();
        let instance = runtime
            .instantiate("fixture", &component, &context, state.caps().clone())
            .expect("instantiate the fixture");
        instance.enable().expect("the fixture enables");
        (runtime, instance, collector)
    }

    fn open_request(view: &str) -> OpenView {
        OpenView {
            view: view.to_owned(),
            argument: None,
            query: String::new(),
            stamp: None,
            rebuild: false,
            remembered: None,
        }
    }

    fn queued_ui(event: UiEvent, seq: u64) -> UiQueued {
        UiQueued {
            event: QueuedEvent::Ui(event),
            stamp: None,
            seq,
            gadget: false,
        }
    }

    fn messages(collector: &crate::console::Collector) -> Vec<String> {
        collector
            .records()
            .iter()
            .map(|record| record.message.clone())
            .collect()
    }

    #[test]
    fn a_view_answer_that_is_an_error_is_the_views_answer_and_a_failed_operation() {
        let (_runtime, instance, collector) = enabled(MINIMAL);

        let opened = instance
            .ui_open(SessionId(1), &open_request("list"))
            .expect("the call does not trap");
        let updated = instance
            .ui_update(SessionId(1), &[], &HostView::default())
            .expect("the call does not trap");

        assert_eq!(opened.err(), Some("the fixture has no views".to_owned()));
        assert_eq!(updated.err(), Some("the fixture has no views".to_owned()));
        let written = messages(&collector);
        assert!(
            written
                .iter()
                .any(|line| line.contains("could not open a view")),
            "{written:?}"
        );
        assert!(
            written
                .iter()
                .any(|line| line.contains("could not update a view")),
            "{written:?}"
        );
    }

    #[test]
    fn describing_the_views_of_a_trapped_instance_fails_and_names_the_gadget() {
        let (_runtime, instance, collector) = enabled(TRAPPING_EXECUTE);
        instance
            .update(&[Queued {
                event: Event::Action("go".into()),
                stamp: None,
            }])
            .expect_err("the guest traps");

        instance
            .ui_describe()
            .expect_err("a trapped instance answers no call");

        let written = messages(&collector);
        assert!(
            written
                .iter()
                .any(|line| line.contains("could not describe its views")),
            "{written:?}"
        );
    }

    #[test]
    fn a_view_call_without_a_request_table_hears_every_event_but_a_native_tasks() {
        let (_runtime, instance, _collector) = enabled(VIEWS);
        instance
            .ui_open(SessionId(1), &open_request("list"))
            .expect("the call does not trap")
            .expect("the view opens");
        let events = [
            queued_ui(UiEvent::Tick("t".into()), 1),
            queued_ui(
                UiEvent::Setting {
                    key: "units".into(),
                    value: "metric".into(),
                },
                2,
            ),
            UiQueued {
                event: QueuedEvent::TaskDone(7),
                stamp: None,
                seq: 3,
                gadget: true,
            },
            queued_ui(UiEvent::Query("zzz".into()), 4),
        ];

        let update = instance
            .ui_update(SessionId(1), &events, &HostView::default())
            .expect("the guest takes every event without a trap")
            .expect("the view answers");

        // The query came after the events the host maps and the one it
        // keeps from the guest, so it reached the view all the same: the
        // list is filtered down to nothing.
        let render = update.render.expect("the changed query renders again");
        assert!(format!("{render:?}").contains("No notes"), "{render:?}");
    }

    #[test]
    fn clearing_the_caps_drains_the_sql_handle_reps_of_the_instance() {
        let (_runtime, instance, _collector) = enabled(MINIMAL);
        instance.with_state_mut(|state| state.sql_handle_reps.extend([4, 5]));

        instance.clear_caps();

        let left = instance.with_state_mut(|state| state.sql_handle_reps.clone());
        assert!(left.is_empty(), "{left:?}");
    }
}
