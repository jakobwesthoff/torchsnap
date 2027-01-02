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

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use wasmtime::Store;

use crate::published_catalog::PublishedCatalog;
use torchsnap_base::console::{Level, Log, Operation, urls_without_secrets};
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMessage;

use super::epoch::{AbortSignal, CallTiming, RunningCall};
use super::exports::{GadgetExports, missing_export};
use super::host::blobs::BlobBound;
use super::into_anyhow;
use super::lane::{Event, Queued, call_stamp, timer_thread};
use super::limits::{CallClass, GuestExport, MAX_HELD_BLOB_BYTES};
use super::requests::{RequestAccess, RequestOwner, request_thread};
use super::slow::{Ended, SlowCallReport};
use super::state::GadgetState;
use crate::bindings::exports::torchsnap::gadget::gadget_events as wit_events;
use crate::bindings::exports::torchsnap::gadget::query as wit_query;
use crate::bindings::exports::torchsnap::gadget::ui as wit_ui;
use crate::bindings::torchsnap::gadget::ui_types;
use crate::session_types::{HostView, QueuedEvent, UiQueued, session_thread};
use std::sync::PoisonError;
use torchsnap_gadget_services::host_api::gadget_status::HostNoteKind;
use torchsnap_gadget_services::host_api::views::{OpenView, SessionId, UiEvent};

/// How many items the first excerpt around a remembered item holds.
const REMEMBERED_EXCERPT: u32 = 50;

/// The part of [`InstanceWiring`](super::wiring::InstanceWiring) that the
/// host code around an instance keeps.
pub(crate) struct HostWiring {
    pub(crate) slow_report: SlowReport,
    pub(crate) on_idle: Box<dyn Fn() + Send + Sync>,
    pub(crate) probe: Arc<dyn crate::start_probe::StartProbe>,
}

/// A loaded WASM gadget instance.
///
/// Wraps the wasmtime Store and typed Gadget bindings. All
/// guest calls go through the Mutex-protected Store to
/// satisfy `Send + Sync` requirements.
///
/// `newest_search` powers a per-instance "latest-wins" elision pattern around
/// the store mutex. WASM components are single-threaded by spec, so search
/// calls serialize on `store.lock()`. While one call runs long, every later
/// keystroke's search call queues on the mutex behind it. Without elision,
/// FIFO drains every queued call after the slow one releases, wasting compute
/// on results the launcher would discard by generation anyway and delaying
/// the user's current query's call behind a chain of stale ones. Each
/// `query.answer` call records its order when it is the newest, and looks
/// again after acquiring the mutex; a call that is
/// older in host order than one already recorded returns without running and
/// answers nothing. The order is the host's, not the order calls reach the
/// instance, so a stale call that arrives late is the one skipped.
pub struct WasmGadgetInstance {
    pub(crate) store: Mutex<Store<GadgetState>>,
    pub(crate) exports: GadgetExports,
    pub(crate) console: Log,
    /// The newest search call in host order this instance was asked. An
    /// order has two parts, which cannot be raised atomically, so a lock
    /// holds it.
    newest_search: Mutex<Option<torchsnap_gadget_services::host_api::search_order::SearchOrder>>,
    /// Told when a search has compared its order with the newest one,
    /// before it waits for the store.
    probe: Arc<dyn crate::start_probe::StartProbe>,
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
    /// The instance's database, for readers that must not wait for the
    /// store.
    database: std::sync::Weak<torchsnap_storage::GuestDatabase>,
    /// The view of each open session, for the records of its later calls,
    /// which get the session's id only.
    open_views: Mutex<HashMap<SessionId, String>>,
}

/// How many guest calls of one instance run or wait for the store, with a
/// way to wait for none.
struct RunningCalls {
    count: Mutex<usize>,
    none: std::sync::Condvar,
    /// When the call that holds the store took it. Calls of one instance
    /// hold the store one at a time, so there is at most one.
    holding_since: Mutex<Option<Instant>>,
    /// Runs each time the last running call ends, outside the count's lock.
    on_idle: Box<dyn Fn() + Send + Sync>,
}

impl RunningCalls {
    fn new(on_idle: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            count: Mutex::default(),
            none: std::sync::Condvar::new(),
            holding_since: Mutex::default(),
            on_idle,
        }
    }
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
        // The hook calls into the host. A panic in it must not end a thread
        // the call was made on, nor panic in a drop that runs while a trap
        // unwinds.
        torchsnap_base::best_effort::discard(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                torchsnap_base::panics::recovering(&self.0.on_idle)
            })),
            "a panic of the hook is recorded by the panic hook",
        );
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
        wiring: HostWiring,
    ) -> Self {
        let abort = store.data_mut().budget.abort_handle();
        let published = Arc::clone(&store.data().published);
        let database = store.data().sql_storage.as_ref().map(Arc::downgrade);
        Self {
            store: Mutex::new(store),
            exports,
            console,
            newest_search: Mutex::new(None),
            database: database.unwrap_or_default(),
            open_views: Mutex::default(),
            probe: wiring.probe,
            slow_report: Arc::new(wiring.slow_report),
            timing,
            abort,
            calls: Arc::new(RunningCalls::new(wiring.on_idle)),
            published,
        }
    }

    /// The entries the instance published last.
    pub(crate) fn published(&self) -> &Arc<PublishedCatalog> {
        &self.published
    }

    /// Waits up to `limit` until no guest call of this instance runs or
    /// waits for the store. Returns whether none does.
    pub(crate) fn wait_no_calls(&self, limit: Duration) -> bool {
        let count = self.calls.count.lock().expect("call count not poisoned");
        let (_count, timed_out) = self
            .calls
            .none
            .wait_timeout_while(count, limit, |running| *running > 0)
            .expect("call count not poisoned");
        !timed_out.timed_out()
    }

    /// Whether a guest call of this instance runs now or waits for the
    /// store.
    pub(crate) fn has_running_calls(&self) -> bool {
        *self.calls.count.lock().expect("call count not poisoned") > 0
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
    /// The instance's database, `None` without one and once the instance
    /// closed it. It takes no lock of the store, so a picture can be opened
    /// while a call runs.
    pub(crate) fn database(&self) -> Option<std::sync::Arc<torchsnap_storage::GuestDatabase>> {
        self.database.upgrade()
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
                torchsnap_base::best_effort::discard(
                    state.wasi_table.delete(resource),
                    "a handle the guest already dropped is not in the table",
                );
            }

            // The guest's blobs go here, so the host frees what they kept
            // alive. The readers close here: the places of the gadget's open
            // readers are the cap's, which the next instance uses too. The
            // transactions go before the connection: their entries hold it.
            state.drain_blobs();
            state.drain_file_readers();
            state.drain_transactions();

            // The store lock is held, so no call of this instance runs, and
            // the guest reaches its database only from inside a call. A
            // transaction still open here was begun by a call that trapped
            // or was stopped before its `COMMIT`, and no later call of this
            // instance will end it. The handles above held the only other
            // lasting references to the connection, so taking it out closes
            // it. A read of one of the gadget's blobs that runs right now
            // holds one more, and the connection closes when that read ends.
            if let Some(storage) = state.sql_storage.take() {
                match storage.rollback_open_transaction() {
                    Ok(false) => {}
                    Ok(true) => torchsnap_base::record!(
                        state.console,
                        Warn,
                        "gadget.cap.sql";
                        "Rolled back the SQL transaction the gadget left open"
                    ),
                    Err(error) => torchsnap_base::record!(
                        state.console,
                        Warn,
                        "gadget.cap.sql", reason = format!("{error:#}");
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

/// What a guest call answered and the console operation it ran under, so
/// the records the host writes about the answer can join the operation.
/// `op` is `None` while the console is off and when the call never started.
pub(crate) struct Traced<T> {
    pub(crate) result: anyhow::Result<T>,
    pub(crate) op: Option<torchsnap_base::console::OpId>,
}

impl<T> Traced<T> {
    /// A call that failed before it began, so it has no operation.
    fn untraced(result: anyhow::Result<T>) -> Self {
        Self { result, op: None }
    }
}

/// Waits shorter than this are not worth a field.
const REPORTED_WAIT_THRESHOLD: Duration = Duration::from_millis(1);

/// The store mutex, held for one guest call, with the call's
/// operation written into the store's state.
struct GuestCall<'a> {
    store: MutexGuard<'a, Store<GadgetState>>,
    /// The call's operation, which names the requests the call started
    /// when the call ends.
    op: &'a Operation,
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

/// Whether the host stopped the call: its time limit, a cut, a SQL
/// statement given up at its deadline or an opener cut at the deadline all
/// end the call with an interrupt.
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
    if let Some(memory) = error.downcast_ref::<torchsnap_storage::SqlMemoryBound>() {
        return Some(memory.to_string());
    }
    let past_memory = || {
        format!(
            "grew past its memory limit of {} MiB",
            bounds.memory_bytes / (1024 * 1024)
        )
    };
    match error.downcast_ref::<BlobBound>() {
        Some(BlobBound::Memory) => return Some(past_memory()),
        Some(BlobBound::Held) => {
            return Some(format!(
                "holds more than {} MiB of blobs",
                MAX_HELD_BLOB_BYTES / (1024 * 1024)
            ));
        }
        None => {}
    }
    match error.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::Interrupt) if state.budget.aborted() => {
            Some("was stopped because the gadget was turned off".to_owned())
        }
        Some(wasmtime::Trap::Interrupt) => Some(format!(
            "ran longer than its time limit of {}",
            describe_duration(bounds.time_limit)
        )),
        Some(wasmtime::Trap::UnreachableCodeReached) if state.limiter.denied() => {
            Some(past_memory())
        }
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

/// Reports the slow calls of one gadget instance: on the gadget's card when
/// it has the card's notes, otherwise in its console. The instantiation,
/// which has no instance to put on a card yet, has none.
pub(crate) struct SlowReport {
    console: Log,
    notes: Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>,
    /// False once the instance left its slot. A call of an old instance
    /// that ends after a new one started must not touch the new one's note,
    /// and one that never ends must not keep a note on a gadget that is
    /// off. The lock is held across each note change, so a retire cannot
    /// slip between the check and the change.
    live: Mutex<bool>,
}

impl SlowReport {
    pub(crate) fn new(
        console: Log,
        notes: Option<torchsnap_gadget_services::host_api::gadget_status::HostNotes>,
    ) -> Self {
        Self {
            console,
            notes,
            live: Mutex::new(true),
        }
    }

    /// The instance left its slot: no later report changes the card, and a
    /// note of a call that still runs goes, with `resolved` as the record.
    pub(crate) fn retire(&self, resolved: &str) {
        let mut live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        *live = false;
        if let Some(notes) = self.notes.as_ref() {
            notes.clear(HostNoteKind::SlowCall, resolved);
        }
    }
}

/// What a person reads about a call that runs past its slow time.
fn slow_text(call: &str, slow_after: Duration, stop_at: Duration) -> String {
    format!(
        "Its {call} has run for more than {}. Searches skip the gadget until the call ends, \
         and Torchsnap stops the call if it runs longer than {}.",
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
    fn slow(&self, call: &'static str, slow_after: Duration, stop_at: Duration) {
        let live = self.live.lock().unwrap_or_else(PoisonError::into_inner);
        if !*live {
            return;
        }
        let text = slow_text(call, slow_after, stop_at);
        match self.notes.as_ref() {
            // The note writes its own warning record.
            Some(notes) => notes.set(HostNoteKind::SlowCall, text),
            None => torchsnap_base::record!(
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
        match self.notes.as_ref() {
            Some(notes) => notes.clear(HostNoteKind::SlowCall, &text),
            None => torchsnap_base::record!(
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
        state.output.end_call();
        state.current_op = None;
        state.request_access = RequestAccess::NONE;
        state.current_export = None;
        state.current_owner = None;
        state.call_stamp = None;
        // Added before the caller finishes the operation, which is after
        // the call is dropped, so the record is in the thread of each
        // request the call started.
        for id in std::mem::take(&mut state.started_requests) {
            self.op.add_thread(request_thread(id));
        }
        // The outcomes this call was told of and did not take go.
        state.requests.end_call();
    }
}

impl WasmGadgetInstance {
    /// Whether the component exports `gadget-events`, so the gadget scope
    /// can be called.
    pub(crate) fn exports_gadget_events(&self) -> bool {
        self.exports.gadget_events.is_some()
    }

    /// Take the store mutex for one guest call of `op`.
    ///
    /// The call's time limit starts here, once the mutex is held: the wait
    /// behind another call is not part of the call.
    fn begin_call<'a>(&'a self, op: &'a Operation, export: GuestExport) -> GuestCall<'a> {
        self.begin_call_as(op, export, export.class())
    }

    /// [`Self::begin_call`] under `class`, for a call whose export runs
    /// under another class in this place.
    fn begin_call_as<'a>(
        &'a self,
        op: &'a Operation,
        export: GuestExport,
        class: CallClass,
    ) -> GuestCall<'a> {
        let asked = Instant::now();
        // Counted before the store is asked for: a disable that finds the
        // store taken must also find the call, or it takes the gadget for
        // idle and waits out the call's limit instead of cutting it. A call
        // that waits behind another counts as running too.
        let counted = CountedCall::new(&self.calls);
        let mut store = self.store.lock().expect("store not poisoned");
        *self
            .calls
            .holding_since
            .lock()
            .expect("call start not poisoned") = Some(Instant::now());
        let waited = asked.elapsed();
        if waited > REPORTED_WAIT_THRESHOLD {
            op.field("wait", waited);
        }
        store.data_mut().current_op = op.id();
        store.data_mut().output.begin_call(op.id());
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
        GuestCall {
            store,
            op,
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
            Ok(info) => finish_listing(
                op,
                "prefixes",
                &info.prefixes,
                &info.prefixes,
                "Read the gadget's search prefixes",
                "The gadget has no search prefix",
            ),
            Err(error) => op.fail("Could not read the gadget's search prefixes", error),
        }
        result
    }

    /// Call the guest's `gadget-events.update` export with `events`, oldest
    /// first, or with none. The outer `Result` is for traps; the inner one
    /// is the gadget's own answer. Requests the call starts inherit the
    /// newest stamp among the events. The answer comes with the id of the
    /// call's operation, so what the host writes about its effects joins it.
    pub(crate) fn update_traced(
        &self,
        events: &[Queued],
    ) -> Traced<Result<wit_events::GadgetUpdate, String>> {
        self.call_update(events, false)
    }

    /// The `update` call of a start, which brings no event: the gadget says
    /// what it subscribes to and wants done.
    pub(crate) fn first_update_traced(&self) -> Traced<Result<wit_events::GadgetUpdate, String>> {
        self.call_update(&[], true)
    }

    fn call_update(
        &self,
        events: &[Queued],
        first: bool,
    ) -> Traced<Result<wit_events::GadgetUpdate, String>> {
        let guest = match self.gadget_events() {
            Ok(guest) => guest,
            Err(error) => return Traced::untraced(Err(error)),
        };
        let op = self.console.op("gadget.update");
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsUpdate);
        // The completions are handed over now that the store is held: a
        // search that runs in between cannot end the call that was told. A
        // request that a cancel removed after the lane looked is not told.
        // The guest is called even when that leaves no event, as the call
        // still reports the subscriptions and the wishes the gadget has.
        let requests = Arc::clone(&call.data().requests);
        let told: Vec<Queued> = events
            .iter()
            .filter(|queued| match queued.event {
                Event::Completed(id) => requests.deliver(id),
                _ => true,
            })
            .cloned()
            .collect();
        if !told.is_empty() {
            op.field(
                "events",
                event_list(told.iter().map(|queued| &queued.event)),
            );
        }
        for queued in &told {
            match &queued.event {
                Event::Completed(id) => op.add_thread(request_thread(*id)),
                Event::Tick(key) => op.add_thread(timer_thread(key)),
                _ => {}
            }
        }
        call.data_mut().call_stamp = call_stamp(&told);
        let wit: Vec<wit_events::GadgetEvent> =
            told.iter().map(|queued| wit_event(&queued.event)).collect();
        let request = wit_events::UpdateRequest { events: wit };
        let result = guest
            .call_update(&mut *call, &request)
            .map_err(|trap| call.trapped(&op, "call the gadget's update()", trap));
        drop(call);
        let id = op.id();
        // A success and a failure each say what the call was for.
        let what = UpdateSubject::of(first, &told);
        let (done, attempted) = match what {
            UpdateSubject::Events(_) => ("Handled", "handle"),
            UpdateSubject::FirstUpdate | UpdateSubject::WaitingTasks => ("Ran", "run"),
        };
        match &result {
            Ok(Ok(update)) => {
                let mut level = Level::Debug;
                if first {
                    op.field("subscriptions", update.subscriptions.len());
                    op.field("effects", update.effects.len());
                    // A gadget that asks for nothing is the usual case.
                    if update.subscriptions.is_empty()
                        && update.effects.is_empty()
                        && update.wake.is_empty()
                        && !update.wake_gadget
                    {
                        level = Level::Trace;
                    }
                }
                op.finish_at(level, format_args!("{done} {what}"));
            }
            Ok(Err(message)) => op.fail(
                format_args!("Could not {attempted} {what}"),
                &urls_without_secrets(message),
            ),
            Err(error) => op.fail(format_args!("Could not {attempted} {what}"), error),
        }
        Traced { result, op: id }
    }

    /// [`Self::update_traced`] without the operation, for the tests that
    /// only read the answer.
    #[cfg(test)]
    pub(crate) fn update(
        &self,
        events: &[Queued],
    ) -> anyhow::Result<Result<wit_events::GadgetUpdate, String>> {
        self.update_traced(events).result
    }

    /// Ask a test fixture to run one of its probes: `method` and `payload`
    /// travel as the action `<method>\n<payload>` in an `update` call, and
    /// the fixture answers `Ok` as one `fail` effect and `Err` as
    /// the update's error arm. The action carries a fresh stamp, as a user's
    /// does. The outer `Result` is for traps.
    #[cfg(test)]
    #[allow(clippy::type_complexity)]
    pub(crate) fn probe(
        &self,
        method: &str,
        payload: &str,
    ) -> anyhow::Result<Result<String, String>> {
        use crate::bindings::torchsnap::gadget::ui_types::Effect;
        let action = Queued {
            event: Event::Action(format!("{method}\n{payload}")),
            stamp: Some(super::host::test_support::stamp_aged(Duration::ZERO)),
        };
        Ok(self
            .update(&[action])?
            .map(|update| match update.effects.as_slice() {
                [Effect::Fail(reply)] => reply.clone(),
                other => panic!("the probe `{method}` answered {other:?}, not one fail"),
            }))
    }

    /// Call the guest's `gadget-events.stats` export for a settings page
    /// item.
    #[allow(clippy::type_complexity)]
    pub(crate) fn stats(
        &self,
        item: &str,
    ) -> anyhow::Result<Result<crate::bindings::torchsnap::gadget::tree::Tree, String>> {
        let guest = self.gadget_events()?;
        let op = self.console.op("gadget.stats");
        op.field("item", item);
        let mut call = self.begin_call(&op, GuestExport::GadgetEventsStats);
        let result = guest
            .call_stats(
                &mut *call,
                &wit_events::StatsRequest {
                    item: item.to_owned(),
                },
            )
            .map_err(|trap| call.trapped(&op, "call the gadget's stats()", trap));
        drop(call);
        op.field("item", item);
        match &result {
            Ok(Ok(_)) => op.finish_at(Level::Debug, format!("Read the statistics \"{item}\"")),
            Ok(Err(message)) => {
                op.fail(
                    format!("Could not read the statistics \"{item}\""),
                    &urls_without_secrets(message),
                );
            }
            Err(error) => op.fail(format!("Could not read the statistics \"{item}\""), error),
        }
        result
    }

    /// Call the guest's `ui.describe` export: the views the gadget has.
    pub(crate) fn ui_describe(
        &self,
    ) -> anyhow::Result<Vec<crate::bindings::torchsnap::gadget::ui_types::ViewInfo>> {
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
            Ok(views) => {
                let names: Vec<&str> = views.iter().map(|view| view.name.as_str()).collect();
                // A view's prefix opens it, so the record names it beside
                // the view: it is not among the gadget's search prefixes.
                let shown: Vec<String> = views
                    .iter()
                    .map(|view| match &view.prefix {
                        Some(prefix) => format!("{} (prefix {})", view.name, prefix.trim()),
                        None => view.name.clone(),
                    })
                    .collect();
                let prefixes: Vec<&str> = views
                    .iter()
                    .filter_map(|view| view.prefix.as_deref())
                    .collect();
                if !prefixes.is_empty() {
                    op.field("prefixes", prefixes.join(", "));
                }
                finish_listing(
                    op,
                    "views",
                    &names,
                    &shown,
                    "Read the gadget's views",
                    "The gadget has no view",
                );
            }
            Err(error) => op.fail("Could not read the gadget's views", error),
        }
        result
    }

    fn ui(&self) -> anyhow::Result<&wit_ui::Guest> {
        self.exports.ui.as_ref().ok_or_else(|| missing_export("ui"))
    }

    /// Call the guest's `ui.open` for session `id`. The outer `Result` is
    /// for traps; the inner one is the view's own answer. The answer comes
    /// with the id of the call's operation.
    pub(crate) fn ui_open_traced(
        &self,
        id: SessionId,
        request: &OpenView,
    ) -> Traced<Result<ui_types::ViewUpdate, String>> {
        let guest = match self.ui() {
            Ok(guest) => guest,
            Err(error) => return Traced::untraced(Err(error)),
        };
        let op = self
            .console
            .op("gadget.ui.open")
            .with_thread(session_thread(id));
        op.field("view", request.view.as_str());
        // The item the launcher remembered for the view, so the first excerpt
        // of its list or grid centres on it.
        let collections = request
            .remembered
            .iter()
            .map(|item| ui_types::CollectionState {
                key_path: item.key_path.clone(),
                start: 0,
                count: REMEMBERED_EXCERPT,
                selected: Some(item.key.clone()),
                visible: None,
            })
            .collect();
        let wit = ui_types::OpenRequest {
            view: request.view.clone(),
            surface: match request.surface {
                torchsnap_gadget_ui::Surface::Settings => ui_types::Surface::Settings,
                _ => ui_types::Surface::Launcher,
            },
            argument: request.argument.clone(),
            query: request.query.clone(),
            collections,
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
        let traced = Traced {
            op: op.id(),
            result,
        };
        if matches!(traced.result, Ok(Ok(_))) {
            self.open_views().insert(id, request.view.clone());
        }
        self.finish_ui_op(op, ViewCall::Open, Some(&request.view), &traced.result);
        traced
    }

    /// [`Self::ui_open_traced`] without the operation.
    #[cfg(test)]
    pub(crate) fn ui_open(
        &self,
        id: SessionId,
        request: &OpenView,
    ) -> anyhow::Result<Result<ui_types::ViewUpdate, String>> {
        self.ui_open_traced(id, request).result
    }

    /// Call the guest's `ui.update` for session `id` with its events. The
    /// answer comes with the id of the call's operation.
    pub(crate) fn ui_update_traced(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> Traced<Result<ui_types::ViewUpdate, String>> {
        let guest = match self.ui() {
            Ok(guest) => guest,
            Err(error) => return Traced::untraced(Err(error)),
        };
        let op = self
            .console
            .op("gadget.ui.update")
            .with_thread(session_thread(id));
        let state = host_state(host);
        let mut call = self.begin_call(&op, GuestExport::UiUpdate);
        call.data_mut().current_owner = Some(RequestOwner::Session(id));
        // The completions are handed over now that the store is held: a
        // request that a cancel removed after the lane looked is not told.
        let requests = Arc::clone(&call.data().requests);
        let told: Vec<&UiQueued> = events
            .iter()
            .filter(|queued| match queued.event {
                QueuedEvent::Completed(request) => requests.deliver(request),
                QueuedEvent::Ui(_) => true,
            })
            .collect();
        if !told.is_empty() {
            op.field(
                "events",
                event_list(told.iter().map(|queued| &queued.event)),
            );
        }
        for queued in &told {
            if let QueuedEvent::Completed(request) = queued.event {
                op.add_thread(request_thread(request));
            }
        }
        // The requests the call starts inherit the newest stamp among its
        // events, completions included.
        call.data_mut().call_stamp = told
            .iter()
            .filter_map(|queued| queued.stamp)
            .max_by_key(|stamp| stamp.value);
        let wit: Vec<ui_types::Event> = told
            .iter()
            .map(|queued| match &queued.event {
                QueuedEvent::Ui(UiEvent::Query(text)) => {
                    ui_types::Event::QueryChanged(text.clone())
                }
                QueuedEvent::Ui(UiEvent::Selected(selection)) => {
                    ui_types::Event::SelectionChanged(selection.as_ref().map(|told| {
                        ui_types::Selection {
                            stop_key_path: told.stop_key_path.clone(),
                            key: told.key.clone(),
                        }
                    }))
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
                QueuedEvent::Ui(UiEvent::Message(text)) => ui_types::Event::Message(text.clone()),
                QueuedEvent::Completed(request) => ui_types::Event::Completed(*request),
            })
            .collect();
        let result = guest
            .call_update(&mut *call, id.0, &wit, &state)
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.update()", trap));
        drop(call);
        let traced = Traced {
            op: op.id(),
            result,
        };
        let view = self.open_views().get(&id).cloned();
        if let Some(view) = &view {
            op.field("view", view.as_str());
        }
        self.finish_ui_op(op, ViewCall::Update, view.as_deref(), &traced.result);
        traced
    }

    /// [`Self::ui_update_traced`] without the operation.
    #[cfg(test)]
    pub(crate) fn ui_update(
        &self,
        id: SessionId,
        events: &[UiQueued],
        host: &HostView,
    ) -> anyhow::Result<Result<ui_types::ViewUpdate, String>> {
        self.ui_update_traced(id, events, host).result
    }

    /// Call the guest's `ui.close` for session `id`.
    /// A close the lane runs for a view the user closed is a view call;
    /// one a turn-off owes runs under `CallClass::Teardown`.
    pub(crate) fn ui_close(&self, id: SessionId, class: CallClass) -> anyhow::Result<()> {
        let guest = self.ui()?;
        let op = self
            .console
            .op("gadget.ui.close")
            .with_thread(session_thread(id));
        let mut call = self.begin_call_as(&op, GuestExport::UiClose, class);
        let result = guest
            .call_close(&mut *call, id.0)
            .map_err(|trap| call.trapped(&op, "call the gadget's ui.close()", trap));
        drop(call);
        let view = self.open_views().remove(&id);
        if let Some(view) = &view {
            op.field("view", view.as_str());
        }
        let view = ViewNamed(view.as_deref());
        match &result {
            Ok(()) => op.finish_at(Level::Debug, format_args!("Closed {view}")),
            Err(error) => op.fail(format_args!("Could not close {view}"), error),
        }
        result
    }

    fn open_views(&self) -> MutexGuard<'_, HashMap<SessionId, String>> {
        self.open_views.lock().expect("open views not poisoned")
    }

    fn finish_ui_op(
        &self,
        op: Operation,
        call: ViewCall,
        view: Option<&str>,
        result: &anyhow::Result<Result<ui_types::ViewUpdate, String>>,
    ) {
        let (done, attempted) = match call {
            ViewCall::Open => ("Opened", "open"),
            ViewCall::Update => ("Updated", "update"),
        };
        let view = ViewNamed(view);
        match result {
            Ok(Ok(_)) => op.finish_at(Level::Debug, format_args!("{done} {view}")),
            Ok(Err(message)) => op.fail(
                format_args!("Could not {attempted} {view}"),
                &urls_without_secrets(message),
            ),
            Err(error) => op.fail(format_args!("Could not {attempted} {view}"), error),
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
            Ok(()) => op.finish("Enabled the gadget"),
            Err(error) => op.fail(
                "Could not enable the gadget",
                &urls_without_secrets(&format!("{error:#}")),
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
            Ok(()) => op.finish("Disabled the gadget"),
            Err(error) => op.fail("Could not disable the gadget", error),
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
        order: torchsnap_gadget_services::host_api::search_order::SearchOrder,
    ) -> anyhow::Result<Option<(crate::ui_tree::SearchAnswer, bool)>> {
        use crate::ui_tree::SearchAnswer;

        // A component without the export offers nothing, so an empty answer
        // takes nothing back.
        let Some(guest) = &self.exports.query else {
            return Ok(Some((SearchAnswer::default(), false)));
        };

        let newest = || {
            self.newest_search
                .lock()
                .expect("newest search not poisoned")
        };
        let overtaken = || newest().is_some_and(|newest| newest > order);

        // A call already older than one recorded is skipped without waiting
        // for the store; any other call is the newest now.
        let skip_now = overtaken();
        if !skip_now {
            let mut newest = newest();
            *newest = (*newest).max(Some(order));
        }

        self.probe.search_registered();

        if skip_now {
            return Ok(None);
        }

        let op = self.console.op("gadget.search");
        op.field("query", urls_without_secrets(query));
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
                },
            )
            .map_err(|trap| call.trapped(&op, "call the gadget's query.answer()", trap));
        drop(call);
        match response {
            Ok(response) => {
                op.discard();
                Ok(Some(crate::bindings::lift_search_response(response)))
            }
            Err(error) => {
                op.fail("Could not answer the search", &error);
                Err(error)
            }
        }
    }
}

/// A guest call of a view that answers with the view's new state.
#[derive(Clone, Copy)]
enum ViewCall {
    Open,
    Update,
}

/// How a record names the view of a session, which it may not know: the open
/// failed, or the session never had one.
struct ViewNamed<'a>(Option<&'a str>);

impl std::fmt::Display for ViewNamed<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            Some(view) => write!(f, "the view {view}"),
            None => f.write_str("a view"),
        }
    }
}

/// Finishes `op` with the names a gadget listed as the field `field`, and
/// the message saying each as `shown` does, on Trace when it listed none.
fn finish_listing<T: AsRef<str>>(
    op: Operation,
    field: &'static str,
    names: &[T],
    shown: &[impl AsRef<str>],
    listed: &str,
    none: &str,
) {
    let join = |items: &mut dyn Iterator<Item = &str>| items.collect::<Vec<_>>().join(", ");
    op.field("count", names.len());
    if names.is_empty() {
        op.finish_at(Level::Trace, none);
    } else {
        let text = format!("{listed}: {}", join(&mut shown.iter().map(AsRef::as_ref)));
        op.field(field, join(&mut names.iter().map(AsRef::as_ref)));
        op.finish_at(Level::Debug, text);
    }
}

/// What an `update` call was for, as the record's message says it. The
/// `events` field holds the events as the guest got them.
#[derive(Clone, Copy)]
enum UpdateSubject<'a> {
    FirstUpdate,
    /// A call without an event, for tasks the gadget left ready.
    WaitingTasks,
    Events(&'a [Queued]),
}

impl<'a> UpdateSubject<'a> {
    fn of(first: bool, told: &'a [Queued]) -> Self {
        match told {
            _ if first => Self::FirstUpdate,
            [] => Self::WaitingTasks,
            events => Self::Events(events),
        }
    }
}

impl std::fmt::Display for UpdateSubject<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let named = |f: &mut std::fmt::Formatter<'_>, queued: &Queued| match &queued.event {
            Event::Action(_) => f.write_str("an action"),
            Event::SettingsAction(message) => write!(f, "the settings action {message}"),
            Event::Setting { key, .. } => write!(f, "a change of the setting {key}"),
            Event::Shortcut(id) => write!(f, "the shortcut {id}"),
            Event::Completed(_) => f.write_str("the answer to a request"),
            Event::Tick(key) => write!(f, "the timer {key}"),
            Event::ClipboardChanged(_) => f.write_str("a clipboard copy"),
        };
        match self {
            Self::FirstUpdate => f.write_str("the gadget's first update"),
            Self::WaitingTasks => f.write_str("the gadget's waiting tasks"),
            Self::Events([one]) => named(f, one),
            Self::Events(many) => {
                write!(f, "{} events: ", many.len())?;
                for (index, queued) in many.iter().enumerate() {
                    if index > 0 {
                        f.write_str(", ")?;
                    }
                    named(f, queued)?;
                }
                Ok(())
            }
        }
    }
}

/// The events of one call as the console's `events` field shows them:
/// each in its own text form, in the order the guest got them, joined by
/// `, `. Nothing is redacted. A value that holds a `, ` itself reads the
/// same as two events, which the kind words in front tell apart.
fn event_list<E: std::fmt::Display>(events: impl IntoIterator<Item = E>) -> String {
    events
        .into_iter()
        .map(|event| event.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The WIT form of a queued event.
fn wit_event(event: &Event) -> wit_events::GadgetEvent {
    use crate::bindings::torchsnap::gadget::ui_types::SettingChange;
    match event {
        Event::Action(command) => wit_events::GadgetEvent::Action(command.clone()),
        Event::SettingsAction(item) => wit_events::GadgetEvent::SettingsAction(item.clone()),
        Event::Setting { key, value } => wit_events::GadgetEvent::SettingChanged(SettingChange {
            key: key.clone(),
            value: value.clone(),
        }),
        Event::Shortcut(id) => wit_events::GadgetEvent::Shortcut(id.clone()),
        Event::Completed(id) => wit_events::GadgetEvent::Completed(*id),
        Event::Tick(key) => wit_events::GadgetEvent::Tick(key.clone()),
        Event::ClipboardChanged(_) => wit_events::GadgetEvent::ClipboardChanged,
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
/// `Display` is the one line the crash record shows as its cause: the step
/// and the root cause. A caller that waits for the call gets
/// [`GuestCallFailed::root_cause`] alone. The wasm backtrace of a trap is the
/// outermost layer of the wasmtime error and spans several lines, so the
/// whole error hangs off [`GuestCallFailed::cause`] and not off `source()`,
/// which anyhow's `{:#}` would print.
#[derive(Debug, thiserror::Error)]
#[error("{step}: {root_cause}")]
pub struct GuestCallFailed {
    step: &'static str,
    root_cause: String,
    trap: Option<wasmtime::Trap>,
    op: Option<torchsnap_base::console::OpId>,
    cause: anyhow::Error,
}

impl GuestCallFailed {
    /// Why the call failed, without the step: the trap, the bound the call
    /// hit, or the error of a host import.
    pub fn root_cause(&self) -> &str {
        &self.root_cause
    }

    /// The wasm trap behind the failure; `None` when the failure came from
    /// a host import or from lowering or lifting a value.
    pub fn trap(&self) -> Option<wasmtime::Trap> {
        self.trap
    }

    /// The console operation of the failed call, so the records written
    /// after the failure can join it. `None` while the console was off at
    /// the call's start.
    pub fn op(&self) -> Option<torchsnap_base::console::OpId> {
        self.op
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
/// `Display` is `step` and the root cause, one line for the crash record.
/// The whole chain, backtrace included, also goes to the call's console
/// record as the field `trap`. The bound the call hit is the root cause when
/// it hit one.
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
        op: op.id(),
        cause,
    })
}

/// The guest's `enable()` trapped, for example on a guest panic.
/// The outermost layer of a trap is the multi-line wasm backtrace, so
/// Settings show the root cause, the trap itself. The converted error
/// keeps the chain. The bound the call hit is the root cause when it hit
/// one.
fn guest_trapped_because(error: wasmtime::Error, bound: Option<String>) -> anyhow::Error {
    let root_cause = bound.unwrap_or_else(|| error.root_cause().to_string());
    into_anyhow(error)
        .context(GadgetMessage(root_cause))
        .context("call the gadget's enable()")
}

/// What the host tells a view's update, in the WIT's terms: each excerpt
/// with the items on screen, and the image keys it did not keep.
fn host_state(host: &HostView) -> ui_types::HostState {
    let collections = host
        .excerpts
        .iter()
        .map(|excerpt| ui_types::CollectionState {
            key_path: excerpt.key_path.clone(),
            start: excerpt.start,
            count: excerpt.count,
            selected: excerpt.selected.clone(),
            visible: Some(ui_types::ItemRange {
                start: excerpt.visible.start,
                count: excerpt.visible.end.saturating_sub(excerpt.visible.start),
            }),
        })
        .collect();
    ui_types::HostState {
        resend: host.resend,
        collections,
        images_missing: host.images_missing.clone(),
    }
}

#[cfg(test)]
#[path = "instance_tests.rs"]
mod tests;
