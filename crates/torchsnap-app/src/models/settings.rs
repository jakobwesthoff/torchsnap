// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SettingsModel`: the mirror of all settings entries over
//! `SettingsPort`, and the app's only settings writer.
//!
//! A `set` shows at once: the mirror changes, `SettingChanged` goes out
//! and observers re-render in the same frame. The store gets the value
//! later through one ordered writer (section 5.3 of the architecture):
//!
//! - The queue keeps the latest value per key, so rapid changes to one
//!   key (a slider drag) reach the store and the gadget once, with the
//!   final value.
//! - A drain starts after 150 ms without a new `set`, and at once when
//!   any window closes. Quit writes on the main thread through
//!   `flush_blocking`. At most one drain runs; it writes all queued keys
//!   with one save.
//! - Each value handed to a drain is remembered per key until its echo
//!   arrives. The store announces every written key with the value it
//!   holds then, and those announcements come back through the pump. An
//!   announcement that equals a remembered value is our echo: it and every
//!   older remembered value of the key are forgotten. The echo of a value
//!   that a newer write of ours has replaced is dropped. The echo of the
//!   newest value is applied like any change, since it is the store's
//!   current value and the mirror must end there even when another writer
//!   announced a different value in between. An announcement equal to no
//!   remembered value is a change from elsewhere.
//! - A failed save stays visible as state (`save_failure`) until a write
//!   of this model succeeds, so a window opened later still shows it. The
//!   store keeps the values in memory and every save writes the whole file,
//!   so the next successful save carries the failed values too. A save is
//!   tried again by the next change, by `retry_save` and at quit. A window
//!   announces the failure when it appears, after each failed Retry, and
//!   after a save that fails again at most once per `REALERT_AFTER`
//!   (`SaveState::alerts`).
//! - The quit write repeats the values of the running drain only while
//!   its job has not written them; a job that wrote leaves them to the
//!   store, which may hold a newer value of the same key by then.
//! - A drain remembers, per key, the value the store held when the drain
//!   was handed out. A value of a lost drain, or of a job that died inside
//!   `port.write`, is written at quit only while the store still holds that
//!   value (the job never wrote) or the value itself (it wrote before it
//!   died). Any other value was stored from elsewhere after the drain, and
//!   its announcement may not have reached the model yet, so it stays. A
//!   value of a lost drain is compared again when a later drain hands it
//!   out. A write from elsewhere that restores exactly the remembered
//!   value goes unnoticed, and so does one that lands between a drain's
//!   hand-out and its job's write, or between the quit's read of the store
//!   and its write.
//! - A lag of the subscription (`Broadcast::Lagged`) reloads every entry
//!   and forgets all remembered values: a lost echo must not make a later
//!   change from elsewhere look like ours.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Subscription, Task};
use serde_json::Value;
use torchsnap_core::settings::SettingChange;
use torchsnap_core::settings::keys::{self, SettingKey};

use crate::bridge::call::BlockingPool;
use crate::bridge::pump::{self, Broadcast};
use crate::ports::PortError;
use crate::ports::settings::SettingsPort;

/// How long the writer waits for more changes before it writes.
pub const QUIET_PERIOD: Duration = Duration::from_millis(150);

/// A setting's value changed in the mirror, by this app or from
/// elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingChanged {
    pub key: String,
}

/// Writing the settings to disk failed. The mirror and the store keep the
/// new values in memory; the next successful drain saves them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsSaveFailed {
    pub error: PortError,
    /// The keys the failed drain carried.
    pub keys: Vec<String>,
}

/// A save succeeded after one had failed: the failure is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsSaved;

/// What a window shows about saving the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveState {
    /// Why the last write failed, while no later write has succeeded.
    pub failure: Option<PortError>,
    /// A Retry runs: from the press until the write that carries it ends.
    pub retrying: bool,
    /// How many times the failure that shows was announced again: once for
    /// each Retry that ended in a failure, and once for an ordinary save
    /// that failed again when [`REALERT_AFTER`] has passed since the
    /// failure appeared or was last announced. A window keys its alert by
    /// it, so assistive technology announces the failure again although
    /// the message is the same.
    pub alerts: u64,
}

/// What a window shows while a Retry of a failed save runs.
pub const RETRYING_SAVE: &str = "Retrying to save the settings...";

/// The shortest time between two announcements of a failed save that
/// nobody retried, so a run of changes on a failing disk is announced once
/// in this time, not with every change.
pub const REALERT_AFTER: Duration = Duration::from_secs(30);

/// Adds `more` to `batch`; a value replaces one of the same key.
fn merge_values(batch: &mut Vec<(String, Value)>, more: Vec<(String, Value)>) {
    for (key, value) in more {
        match batch.iter_mut().find(|(present, _)| *present == key) {
            Some((_, slot)) => *slot = value,
            None => batch.push((key, value)),
        }
    }
}

/// A value handed to a drain, with what the store held for its key at that
/// moment.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sent {
    key: String,
    value: Value,
    /// The store's value for `key` when the drain was handed out; `null`
    /// when the key was absent.
    before: Value,
    /// The value was lost with an earlier drain and is handed out again
    /// unchanged, so it may be older than a write from elsewhere. A value
    /// the user set since is not carried: it is the newest.
    carried: bool,
}

impl Sent {
    fn as_pair(&self) -> (&String, &Value) {
        (&self.key, &self.value)
    }

    fn into_pair(self) -> (String, Value) {
        (self.key, self.value)
    }
}

/// What the job of a drain did with the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JobOutcome {
    /// The job has not written: it may not have started, or it was told
    /// by quit to write nothing.
    NotRun,
    /// The job entered `port.write` and has not come back. Quit finds this
    /// outcome only when the job died there, as it waits for a job that
    /// still writes.
    Writing,
    /// The job wrote and the save succeeded.
    Saved,
    /// The job wrote and the save failed, so the store holds the values
    /// in memory only.
    SaveFailed,
}

/// The state drain jobs and the quit write share; always read and changed
/// under its mutex.
struct WriteState {
    /// Raised by quit. A job writes only while it is the number it was
    /// started under, so a job that starts late writes nothing over what
    /// quit saved.
    order: u64,
    /// The drain `job` belongs to; quit counts an outcome only for the
    /// drain it takes. A job of an earlier drain that runs late would
    /// otherwise vouch for the running one. No current path reaches this:
    /// quit raises `order` before it reads, so such a job returns before it
    /// records anything. The guard keeps a later change to that ordering
    /// from silently dropping a drain's values.
    job_drain: u64,
    job: JobOutcome,
}

fn lock_state(state: &Mutex<WriteState>) -> std::sync::MutexGuard<'_, WriteState> {
    // A panic that poisons the mutex happens inside `port.write`, after
    // the job recorded `Writing` and before it records the final outcome,
    // so the fields are never half-set.
    state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct SettingsModel {
    port: Arc<dyn SettingsPort>,
    entries: HashMap<String, Value>,
    /// Changes waiting for the next drain, latest value per key, in the
    /// order their keys were first queued.
    queue: Vec<(String, Value)>,
    /// Per key: the values of our writes whose echo has not arrived,
    /// oldest first. A removed key is written as `Value::Null`.
    pending: HashMap<String, VecDeque<Value>>,
    pool: BlockingPool,
    quiet_timer: Option<Task<()>>,
    drain: Option<Task<()>>,
    /// What the running drain writes. Quit writes it again itself unless
    /// the drain's job has written it already: a job that may not have
    /// started leaves it to quit.
    in_flight: Vec<Sent>,
    /// Orders the drain jobs against the quit write and tells quit what
    /// the running drain's job did. A job holds the lock while it writes.
    write_state: Arc<Mutex<WriteState>>,
    /// The number of drains started; the latest one is the running drain.
    drain_count: u64,
    /// Why the last write failed, until a write of this model succeeds.
    /// A save by another component (the update machine, a gadget install)
    /// that succeeds meanwhile writes the same values but is not seen
    /// here.
    save_failure: Option<PortError>,
    /// A Retry arrived while a drain was running; it gets one more
    /// attempt when that drain ends in a failure.
    retry_requested: bool,
    /// See [`SaveState::retrying`].
    retrying: bool,
    /// See [`SaveState::alerts`].
    alerts: u64,
    /// When the failure that shows was last announced: when it appeared, a
    /// Retry failed or it was announced again. [`REALERT_AFTER`] counts
    /// from here. On the executor's clock, so tests can move it.
    last_alert: Option<Instant>,
    /// The values of a drain whose job was lost (cancelled or panicked),
    /// so it is unknown whether the store got them or announced them.
    /// They are sent again with the next write. Kept apart from `queue`:
    /// a queued key ignores changes from elsewhere, and these must not.
    unsent: Vec<Sent>,
    /// Keys whose wrong-typed value was logged already.
    logged_wrong_types: RefCell<HashSet<&'static str>>,
    _pump: Task<()>,
    _window_closed: Subscription,
}

impl EventEmitter<SettingChanged> for SettingsModel {}
impl EventEmitter<SettingsSaveFailed> for SettingsModel {}
impl EventEmitter<SettingsSaved> for SettingsModel {}

impl SettingsModel {
    pub fn new(port: Arc<dyn SettingsPort>, cx: &mut Context<Self>) -> Self {
        Self::with_pool(port, BlockingPool::Core, cx)
    }

    /// A model whose writes run on `pool`; tests pass the test executor.
    pub fn with_pool(
        port: Arc<dyn SettingsPort>,
        pool: BlockingPool,
        cx: &mut Context<Self>,
    ) -> Self {
        let _pump = pump::pump(port.changes(), cx.weak_entity(), cx, Self::apply);
        // A closed window may have been the last place a change was
        // made, and the app may quit or crash next; its changes are
        // written now instead of after the quiet period.
        let this = cx.weak_entity();
        let _window_closed = cx.on_window_closed(move |cx, _| {
            torchsnap_ui::released::ignore_released(this.update(cx, |this, cx| this.flush(cx)));
        });
        Self {
            entries: port.entries().into_iter().collect(),
            port,
            queue: Vec::new(),
            pending: HashMap::new(),
            pool,
            quiet_timer: None,
            drain: None,
            in_flight: Vec::new(),
            write_state: Arc::new(Mutex::new(WriteState {
                order: 0,
                job_drain: 0,
                job: JobOutcome::NotRun,
            })),
            drain_count: 0,
            save_failure: None,
            retry_requested: false,
            retrying: false,
            alerts: 0,
            last_alert: None,
            unsent: Vec::new(),
            logged_wrong_types: RefCell::default(),
            _pump,
            _window_closed,
        }
    }

    // =========================================================
    // Reading
    // =========================================================

    /// The value of `K`; its default when unset or of the wrong type,
    /// which is logged once per key.
    pub fn get<K: SettingKey>(&self) -> K::Value {
        match keys::read::<K>(self.entries.get(K::KEY)) {
            Ok(value) => value,
            Err((default, wrong)) => {
                if self.logged_wrong_types.borrow_mut().insert(wrong.key) {
                    log::warn!(
                        "setting {} holds {}, which is not of its type; using the default",
                        wrong.key,
                        wrong.found
                    );
                }
                default
            }
        }
    }

    /// A key outside the typed table: a gadget's `gadgets.<id>.*` or
    /// `enabled.<id>`.
    pub fn get_raw(&self, key: &str) -> Option<&Value> {
        self.entries.get(key)
    }

    // =========================================================
    // Writing
    // =========================================================

    pub fn set<K: SettingKey>(&mut self, value: K::Value, cx: &mut Context<Self>) {
        self.set_raw(K::KEY, keys::to_stored::<K>(&value), cx);
    }

    /// Sets `key` to `value`; `null` removes the key. A value equal to the
    /// mirror's changes nothing.
    pub fn set_raw(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        if self.mirrored(key) == value {
            return;
        }
        self.mirror(key, value.clone());
        cx.emit(SettingChanged {
            key: key.to_owned(),
        });
        cx.notify();

        match self.queue.iter_mut().find(|(queued, _)| queued == key) {
            Some((_, queued)) => *queued = value,
            None => self.queue.push((key.to_owned(), value)),
        }
        // A new timer replaces the old one, which cancels it.
        self.quiet_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(QUIET_PERIOD).await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.start_drain(cx)),
            );
        }));
    }

    /// Starts writing the queue now instead of after the quiet period.
    /// For a window that closes.
    pub fn flush(&mut self, cx: &mut Context<Self>) {
        self.start_drain(cx);
    }

    /// Writes everything not yet on disk on the calling thread and returns
    /// when it is on disk: what the running drain carries unless its job
    /// has written it already, the values of a lost drain and the queue,
    /// the queue's value winning. Only for quit, where nothing may wait
    /// for a later frame. A drain job that has not started by then writes
    /// nothing afterwards; one that is writing finishes first.
    ///
    /// Values a job has written are not written again: another component
    /// may have stored a newer value of the same key since, and quit must
    /// not put the older one back. The same holds for the values of a lost
    /// drain and of a job that died inside the write: such a value is
    /// written only while the store holds what it held when the drain was
    /// handed out, or the value itself (see [`Sent`]).
    ///
    /// The two states of a drain whose job has not come back are judged
    /// differently. A job that never started has not touched the store, so
    /// the value the user set last wins over what is stored, as the queue
    /// does; only a value carried over from a lost drain is compared with
    /// the store. A job that died inside the write may have stored its
    /// values, so all of them are compared.
    ///
    /// When the job's save failed, or the job died inside the write, the
    /// store holds its values in memory, so the write happens even with
    /// nothing to carry and saves the whole store. The same holds while a
    /// save has failed.
    pub fn flush_blocking(&mut self) -> Result<(), PortError> {
        self.quiet_timer = None;
        self.retry_requested = false;
        // The quit write takes the Retry's place.
        self.retrying = false;
        // Dropping the task ends the drain: its result is not wanted.
        let drain_was_running = self.drain.take().is_some();
        // Locked before the batch is built, so a job cannot change its
        // outcome in between.
        let write_state = self.write_state.clone();
        let mut state = lock_state(&write_state);
        // The outcome of a drain that has ended, or of an earlier drain
        // whose job ran late, says nothing about the drain quit takes.
        let outcome = if drain_was_running && state.job_drain == self.drain_count {
            state.job
        } else {
            JobOutcome::NotRun
        };
        let in_flight = std::mem::take(&mut self.in_flight);
        // Only values that may be older than a write from elsewhere are
        // compared with the store, so it is read when there are any.
        let store = (outcome == JobOutcome::Writing
            || !self.unsent.is_empty()
            || in_flight.iter().any(|sent| sent.carried))
        .then(|| self.stored_values());
        let mut save_anyway = false;
        let mut batch: Vec<(String, Value)> = match outcome {
            // Written again below, so its echoes are awaited again.
            JobOutcome::NotRun => {
                self.forget_awaited(in_flight.iter().map(Sent::as_pair));
                // The job never wrote, so a value the user set last wins
                // over what is stored, like the queue below. A value carried
                // from a lost drain may be older than a write from elsewhere.
                in_flight
                    .into_iter()
                    .filter(|sent| {
                        !sent.carried
                            || Self::unchanged_since(
                                sent,
                                store.as_ref().expect("read for a carried value"),
                            )
                    })
                    .map(Sent::into_pair)
                    .collect()
            }
            // The job died inside the write. The store holds the values in
            // memory when it died in the save, so the store is saved.
            JobOutcome::Writing => {
                save_anyway = true;
                self.forget_awaited(in_flight.iter().map(Sent::as_pair));
                let store = store.as_ref().expect("read for a dead job");
                in_flight
                    .into_iter()
                    .filter(|sent| Self::unchanged_since(sent, store))
                    .map(Sent::into_pair)
                    .collect()
            }
            // The echoes of what the job wrote are still on their way.
            JobOutcome::Saved => {
                self.save_failure = None;
                self.last_alert = None;
                Vec::new()
            }
            JobOutcome::SaveFailed => {
                save_anyway = true;
                Vec::new()
            }
        };
        let unsent = std::mem::take(&mut self.unsent);
        let unsent_pairs: Vec<(String, Value)> = match &store {
            Some(store) => unsent
                .into_iter()
                .filter(|sent| Self::unchanged_since(sent, store))
                .map(Sent::into_pair)
                .collect(),
            None => Vec::new(),
        };
        merge_values(&mut batch, unsent_pairs);
        merge_values(&mut batch, std::mem::take(&mut self.queue));
        if batch.is_empty() && self.save_failure.is_none() && !save_anyway {
            return Ok(());
        }
        self.await_echoes(batch.iter().map(|(key, value)| (key, value)));
        state.order += 1;
        let result = self.port.write(batch);
        drop(state);
        self.save_failure = result.as_ref().err().cloned();
        // No window draws after the quit write, so its failure is not
        // announced.
        if self.save_failure.is_none() {
            self.last_alert = None;
        }
        result
    }

    /// Why the last write failed, while no later write of this model has
    /// succeeded.
    pub fn save_failure(&self) -> Option<&PortError> {
        self.save_failure.as_ref()
    }

    pub fn save_state(&self) -> SaveState {
        SaveState {
            failure: self.save_failure.clone(),
            retrying: self.retrying,
            alerts: self.alerts,
        }
    }

    /// Writes again after a failed save: one drain, even with an empty
    /// queue, since the store holds the failed values and a save writes
    /// them all. Does nothing without a failure. The Retry runs
    /// ([`SaveState::retrying`]) until the drain that carries it ends.
    pub fn retry_save(&mut self, cx: &mut Context<Self>) {
        if self.save_failure.is_none() {
            return;
        }
        self.retrying = true;
        cx.notify();
        if self.drain.is_some() {
            self.retry_requested = true;
            return;
        }
        self.drain_now(true, cx);
    }

    /// Whether changes wait for the store or a drain is running.
    pub fn is_writing(&self) -> bool {
        !self.queue.is_empty() || self.drain.is_some()
    }

    fn start_drain(&mut self, cx: &mut Context<Self>) {
        self.drain_now(false, cx);
    }

    /// Starts a drain unless one runs. An empty batch is written only for
    /// a retry (`save_anyway`), which saves the store as it is.
    fn drain_now(&mut self, save_anyway: bool, cx: &mut Context<Self>) {
        self.quiet_timer = None;
        if self.drain.is_some() {
            // The running drain starts the next one when it ends.
            return;
        }
        let batch = self.take_queue();
        if batch.is_empty() && !save_anyway {
            return;
        }
        let port = self.port.clone();
        let sent = batch.clone();
        self.in_flight = batch.clone();
        let batch: Vec<(String, Value)> = batch.into_iter().map(Sent::into_pair).collect();
        self.drain_count += 1;
        let drain_id = self.drain_count;
        let write_state = self.write_state.clone();
        let started_under = lock_state(&write_state).order;
        let job = self.pool.run(cx, move || {
            let mut state = lock_state(&write_state);
            if state.order != started_under {
                return Ok(());
            }
            // Quit can find the job in this state only when the write
            // panicked, since quit waits for the lock otherwise.
            state.job_drain = drain_id;
            state.job = JobOutcome::Writing;
            let result = port.write(batch);
            // Recorded before the lock is released, so quit sees the
            // outcome together with the store the write left.
            state.job = if result.is_ok() {
                JobOutcome::Saved
            } else {
                JobOutcome::SaveFailed
            };
            result
        });
        self.drain = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.drain_finished(sent, result, cx)),
            );
        }));
    }

    /// Hands the unsent values and the queue to a drain: each value now
    /// waits for its echo. A queued value replaces an unsent one of the
    /// same key and takes the store's current value as its baseline. An
    /// unsent value is handed out again with the baseline of the drain that
    /// lost it, unless the store changed since: then someone else wrote it,
    /// and the value is dropped.
    fn take_queue(&mut self) -> Vec<Sent> {
        let unsent = std::mem::take(&mut self.unsent);
        let queued = std::mem::take(&mut self.queue);
        let store = (!unsent.is_empty() || !queued.is_empty()).then(|| self.stored_values());
        let mut batch: Vec<Sent> = match &store {
            Some(store) => unsent
                .into_iter()
                .filter(|sent| Self::unchanged_since(sent, store))
                .collect(),
            None => Vec::new(),
        };
        for (key, value) in queued {
            let before = store
                .as_ref()
                .and_then(|store| store.get(&key))
                .cloned()
                .unwrap_or(Value::Null);
            match batch.iter_mut().find(|sent| sent.key == key) {
                Some(sent) => {
                    sent.value = value;
                    sent.before = before;
                    sent.carried = false;
                }
                None => batch.push(Sent {
                    key,
                    value,
                    before,
                    carried: false,
                }),
            }
        }
        self.await_echoes(batch.iter().map(Sent::as_pair));
        batch
    }

    /// What the store holds, by key; an absent key is not in the map.
    fn stored_values(&self) -> HashMap<String, Value> {
        self.port.entries().into_iter().collect()
    }

    /// Whether the store still holds what it held when `sent` was handed
    /// out (the drain never wrote it) or `sent`'s value (it wrote it). Any
    /// other value was stored from elsewhere since.
    fn unchanged_since(sent: &Sent, store: &HashMap<String, Value>) -> bool {
        let current = store.get(&sent.key).unwrap_or(&Value::Null);
        *current == sent.before || *current == sent.value
    }

    /// Remembers each value of `batch` until its echo arrives.
    fn await_echoes<'a>(&mut self, batch: impl IntoIterator<Item = (&'a String, &'a Value)>) {
        for (key, value) in batch {
            self.pending
                .entry(key.clone())
                .or_default()
                .push_back(value.clone());
        }
    }

    /// Stops awaiting the echoes of `batch`, one value per key: the
    /// echoes of earlier writes of the same key stay awaited.
    fn forget_awaited<'a>(&mut self, batch: impl IntoIterator<Item = (&'a String, &'a Value)>) {
        for (key, value) in batch {
            let Some(awaited) = self.pending.get_mut(key) else {
                continue;
            };
            if let Some(position) = awaited.iter().rposition(|awaited| awaited == value) {
                awaited.remove(position);
            }
            if awaited.is_empty() {
                self.pending.remove(key);
            }
        }
    }

    fn drain_finished(
        &mut self,
        batch: Vec<Sent>,
        result: Result<Result<(), PortError>, crate::bridge::main_thread::BridgeError>,
        cx: &mut Context<Self>,
    ) {
        let keys: Vec<String> = batch.iter().map(|sent| sent.key.clone()).collect();
        self.drain = None;
        self.in_flight.clear();
        let mut lost = false;
        let failure = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(error) => {
                // The job may never have reached the store's announcements.
                self.forget_awaited(batch.iter().map(Sent::as_pair));
                lost = true;
                Some(PortError::caused_by("Could not save the settings", error))
            }
        };
        let retry = std::mem::take(&mut self.retry_requested);
        // A Retry pressed during this drain gets its own attempt when this
        // one failed, and runs on through it.
        let retry_again = retry && failure.is_some();
        let restart = !self.queue.is_empty() || retry_again;
        let showed_failure = self.save_failure.is_some();
        let now = cx.background_executor().now();
        if self.retrying && !retry_again {
            self.retrying = false;
            if failure.is_some() {
                // Each failed Retry is announced, whatever the interval.
                self.alerts += 1;
                self.last_alert = Some(now);
            }
            // The failure may be the one shown before, which notifies
            // nothing below; the end of the Retry changes the window.
            cx.notify();
        } else if failure.is_some() && !self.retrying {
            if !showed_failure {
                // A failure that appears is announced by the window showing
                // it, and the interval counts from there.
                self.last_alert = Some(now);
            } else if self
                .last_alert
                .is_none_or(|last| now.saturating_duration_since(last) >= REALERT_AFTER)
            {
                self.alerts += 1;
                self.last_alert = Some(now);
                // An error without a cause equals the one shown, which
                // notifies nothing below.
                cx.notify();
            }
        }
        match failure {
            Some(error) => {
                log::error!("saving the settings failed: {error}");
                if lost {
                    self.keep_unsent(&batch);
                }
                // Set before the event, so a subscriber that reads the
                // state sees the failure it is told about.
                if self.save_failure.as_ref() != Some(&error) {
                    self.save_failure = Some(error.clone());
                    cx.notify();
                }
                cx.emit(SettingsSaveFailed { error, keys });
            }
            None => {
                self.last_alert = None;
                if self.save_failure.take().is_some() {
                    cx.emit(SettingsSaved);
                    cx.notify();
                }
            }
        }
        if restart {
            self.drain_now(true, cx);
        }
    }

    /// Remembers the values of a lost drain for the next write, those the
    /// mirror still shows. A key whose mirror value differs changed since
    /// (a newer set of ours is queued, a change from elsewhere is the
    /// store's) and is not sent again. A removed key is `null`.
    fn keep_unsent(&mut self, batch: &[Sent]) {
        for sent in batch {
            if self.mirrored(&sent.key) != sent.value
                || self.unsent.iter().any(|unsent| unsent.key == sent.key)
            {
                continue;
            }
            self.unsent.push(Sent {
                carried: true,
                ..sent.clone()
            });
        }
    }

    // =========================================================
    // Changes from the store
    // =========================================================

    fn apply(&mut self, item: Broadcast<SettingChange>, cx: &mut Context<Self>) {
        match item {
            Broadcast::Item(change) => self.apply_change(change, cx),
            Broadcast::Lagged(missed) => {
                log::warn!("settings: missed {missed} changes, reloading all entries");
                self.reload(cx);
            }
        }
    }

    fn apply_change(&mut self, change: SettingChange, cx: &mut Context<Self>) {
        let mut echo = false;
        if let Some(awaited) = self.pending.get_mut(&change.key)
            && let Some(position) = awaited.iter().position(|value| *value == change.value)
        {
            echo = true;
            let newest = position + 1 == awaited.len();
            awaited.drain(..=position);
            if awaited.is_empty() {
                self.pending.remove(&change.key);
            }
            if !newest {
                return;
            }
        }
        // The store holds a newer value than the one a lost drain left
        // unsent.
        if !echo {
            self.unsent.retain(|unsent| unsent.key != change.key);
        }
        // A queued or unsent value of ours goes to the store after this
        // change, so it wins there; the mirror already shows it.
        if self.queue.iter().any(|(queued, _)| *queued == change.key)
            || (echo && self.unsent.iter().any(|unsent| unsent.key == change.key))
        {
            return;
        }
        if self.mirrored(&change.key) == change.value {
            return;
        }
        self.mirror(&change.key, change.value);
        cx.emit(SettingChanged { key: change.key });
        cx.notify();
    }

    /// Takes every entry from the store again, keeping queued values of
    /// ours, and announces each key that differs. The values of a lost
    /// drain are dropped: a lag cannot tell them from a newer change of
    /// someone else, so the store wins, and the user's change shows as
    /// reverted. `save_failure` stays set, so a Retry can succeed although
    /// the reverted value was never saved.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.unsent.clear();
        let mut fresh: HashMap<String, Value> = self.port.entries().into_iter().collect();
        for (key, value) in &self.queue {
            fresh.insert(key.clone(), value.clone());
        }
        let mut changed: Vec<String> = self
            .entries
            .keys()
            .chain(fresh.keys())
            .filter(|key| self.entries.get(*key) != fresh.get(*key))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        changed.sort();
        self.entries = fresh;
        self.pending.clear();
        for key in changed {
            cx.emit(SettingChanged { key });
        }
        cx.notify();
    }

    fn mirrored(&self, key: &str) -> Value {
        self.entries.get(key).cloned().unwrap_or(Value::Null)
    }

    fn mirror(&mut self, key: &str, value: Value) {
        if value.is_null() {
            self.entries.remove(key);
        } else {
            self.entries.insert(key.to_owned(), value);
        }
    }
}

/// Builds the model over `port`.
pub fn new(port: Arc<dyn SettingsPort>, cx: &mut App) -> Entity<SettingsModel> {
    cx.new(|cx| SettingsModel::new(port, cx))
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use serde_json::json;
    use torchsnap_core::settings::keys::{FrecencyEnabled, UpdatesSkippedVersion};

    use super::*;
    use crate::shell::registry;
    use crate::shell::spec::{OpenRequest, Presentation, WindowId, WindowSpec};
    use crate::test_support::settings::FakeSettings;

    /// The model over `fake`, its writes on the test executor, and every
    /// event it emits.
    struct Rig {
        model: Entity<SettingsModel>,
        changed: Arc<std::sync::Mutex<Vec<String>>>,
        failed: Arc<std::sync::Mutex<Vec<SettingsSaveFailed>>>,
        saved: Arc<std::sync::Mutex<usize>>,
        _subscriptions: Vec<gpui::Subscription>,
    }

    fn rig(fake: &Arc<FakeSettings>, cx: &mut TestAppContext) -> Rig {
        rig_on(fake, BlockingPool::TestExecutor, cx)
    }

    fn rig_on(fake: &Arc<FakeSettings>, pool: BlockingPool, cx: &mut TestAppContext) -> Rig {
        let port: Arc<dyn SettingsPort> = fake.clone();
        let changed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let failed = Arc::new(std::sync::Mutex::new(Vec::new()));
        let saved = Arc::new(std::sync::Mutex::new(0));
        cx.update(|cx| {
            let model = cx.new(|cx| SettingsModel::with_pool(port, pool, cx));
            let on_change = changed.clone();
            let on_failure = failed.clone();
            let on_saved = saved.clone();
            let subscriptions = vec![
                cx.subscribe(&model, move |_, event: &SettingChanged, _| {
                    on_change
                        .lock()
                        .expect("no panics while held")
                        .push(event.key.clone());
                }),
                cx.subscribe(&model, move |_, event: &SettingsSaveFailed, _| {
                    on_failure
                        .lock()
                        .expect("no panics while held")
                        .push(event.clone());
                }),
                cx.subscribe(&model, move |_, _: &SettingsSaved, _| {
                    *on_saved.lock().expect("no panics while held") += 1;
                }),
            ];
            Rig {
                model,
                changed,
                failed,
                saved,
                _subscriptions: subscriptions,
            }
        })
    }

    impl Rig {
        fn changed(&self) -> Vec<String> {
            self.changed.lock().expect("no panics while held").clone()
        }

        fn failed(&self) -> Vec<SettingsSaveFailed> {
            self.failed.lock().expect("no panics while held").clone()
        }

        fn saved(&self) -> usize {
            *self.saved.lock().expect("no panics while held")
        }

        fn failure(&self, cx: &mut TestAppContext) -> Option<PortError> {
            self.model
                .read_with(cx, |model, _| model.save_failure().cloned())
        }

        fn set_raw(&self, key: &str, value: Value, cx: &mut TestAppContext) {
            self.model
                .update(cx, |model, cx| model.set_raw(key, value, cx));
        }

        fn raw(&self, key: &str, cx: &mut TestAppContext) -> Option<Value> {
            self.model
                .read_with(cx, |model, _| model.get_raw(key).cloned())
        }

        fn is_writing(&self, cx: &mut TestAppContext) -> bool {
            self.model.read_with(cx, |model, _| model.is_writing())
        }
    }

    /// Whether the model awaits no echo of any write.
    fn pending_is_empty(rig: &Rig, cx: &mut TestAppContext) -> bool {
        rig.model.read_with(cx, |model, _| model.pending.is_empty())
    }

    /// Lets the quiet period pass and every drain and echo finish.
    fn settle(cx: &mut TestAppContext) {
        cx.executor().advance_clock(QUIET_PERIOD);
        cx.run_until_parked();
    }

    #[gpui::test]
    fn a_set_shows_at_once_and_reaches_the_store_after_the_quiet_period(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);

        rig.set_raw("gadgets.calculator.retentionDays", json!(7), cx);
        assert_eq!(
            rig.raw("gadgets.calculator.retentionDays", cx),
            Some(json!(7))
        );
        assert_eq!(rig.changed(), ["gadgets.calculator.retentionDays"]);
        cx.run_until_parked();
        assert!(
            fake.writes().is_empty(),
            "nothing written before the quiet period"
        );

        settle(cx);
        assert_eq!(
            fake.stored("gadgets.calculator.retentionDays"),
            Some(json!(7))
        );
        assert!(!rig.is_writing(cx));
    }

    #[gpui::test]
    fn two_sets_of_one_key_end_on_the_second_value_with_two_emits(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("randomMascots", json!(true))]);
        let rig = rig(&fake, cx);

        rig.set_raw("randomMascots", json!(false), cx);
        rig.set_raw("randomMascots", json!(true), cx);
        rig.set_raw("randomMascots", json!(false), cx);
        settle(cx);

        assert_eq!(rig.changed().len(), 3);
        assert_eq!(rig.raw("randomMascots", cx), Some(json!(false)));
        assert_eq!(fake.stored("randomMascots"), Some(json!(false)));
        assert_eq!(
            fake.writes(),
            [vec![("randomMascots".to_owned(), json!(false))]],
            "one write with the final value"
        );
    }

    #[gpui::test]
    fn the_echo_of_our_write_emits_nothing(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.set_raw("mascotMode", json!("off"), cx);
        rig.set_raw("mascotMode", json!("sidekick"), cx);
        settle(cx);
        assert_eq!(rig.changed(), ["mascotMode", "mascotMode"]);
    }

    #[gpui::test]
    fn the_echo_of_an_older_write_does_not_undo_a_newer_value(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        // Both writes land before the pump reads the first echo.
        rig.model.update(cx, |model, cx| {
            model.set_raw("mascotMode", json!("off"), cx);
            model.flush_blocking().expect("saves");
            model.set_raw("mascotMode", json!("sidekick"), cx);
            model.flush_blocking().expect("saves");
        });
        cx.run_until_parked();
        assert_eq!(rig.raw("mascotMode", cx), Some(json!("sidekick")));
        assert_eq!(rig.changed(), ["mascotMode", "mascotMode"]);
    }

    #[gpui::test]
    fn a_foreign_change_while_our_write_is_pending_is_applied_after_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        // The gadget host changes the key right after our write landed,
        // before our echo was read.
        fake.after_next_write(|fake| fake.foreign_change("enabled.calculator", json!(true)));

        rig.set_raw("enabled.calculator", json!(false), cx);
        settle(cx);

        assert_eq!(rig.raw("enabled.calculator", cx), Some(json!(true)));
        assert_eq!(rig.changed(), ["enabled.calculator", "enabled.calculator"]);
    }

    #[gpui::test]
    fn a_foreign_change_after_a_lagged_echo_is_applied(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.swallow_next_announcements();
        rig.set_raw("k", json!(1), cx);
        settle(cx);
        // The echo of our write was lost; the subscriber only hears of it.
        fake.lag(1);
        cx.run_until_parked();

        fake.foreign_change("k", json!(2));
        cx.run_until_parked();
        assert_eq!(rig.raw("k", cx), Some(json!(2)));
        fake.foreign_change("k", json!(1));
        cx.run_until_parked();

        assert_eq!(rig.raw("k", cx), Some(json!(1)));
        assert_eq!(rig.changed(), ["k", "k", "k"]);
        assert!(pending_is_empty(&rig, cx));
    }

    #[gpui::test]
    fn a_foreign_change_after_a_failed_drain_is_applied(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!(1), cx);
            // The drain's pool job panicked: nothing was written and no
            // echo will come.
            let batch = model.take_queue();
            model.drain_finished(
                batch,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });

        fake.foreign_change("k", json!(2));
        cx.run_until_parked();
        assert_eq!(rig.raw("k", cx), Some(json!(2)));
        fake.foreign_change("k", json!(1));
        cx.run_until_parked();

        assert_eq!(rig.raw("k", cx), Some(json!(1)));
        assert_eq!(rig.changed(), ["k", "k", "k"]);
        assert_eq!(rig.failed().len(), 1);
        assert!(pending_is_empty(&rig, cx));
    }

    #[gpui::test]
    fn a_foreign_change_between_take_queue_and_our_write_does_not_stick(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        // Someone else writes x just before our v1 reaches the store. The
        // store ends on v1, so the mirror has to end there too.
        fake.before_next_write(|fake| fake.foreign_change("k", json!("x")));

        rig.set_raw("k", json!("v1"), cx);
        settle(cx);

        assert_eq!(fake.stored("k"), Some(json!("v1")));
        assert_eq!(rig.raw("k", cx), Some(json!("v1")));
        // Our set, the foreign x, and the echo that puts v1 back.
        assert_eq!(rig.changed(), ["k", "k", "k"]);
    }

    #[gpui::test]
    fn an_older_echo_is_swallowed_and_a_duplicate_value_matches_the_oldest(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        // Three writes land before the pump reads the first echo: A, B, A.
        rig.model.update(cx, |model, cx| {
            for value in ["A", "B", "A"] {
                model.set_raw("k", json!(value), cx);
                model.flush_blocking().expect("saves");
            }
        });
        cx.run_until_parked();

        assert_eq!(rig.raw("k", cx), Some(json!("A")));
        assert_eq!(rig.changed(), ["k", "k", "k"]);
        assert!(pending_is_empty(&rig, cx));
    }

    #[gpui::test]
    fn a_lag_clears_what_the_running_drain_awaits(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!(1), cx);
            model.flush(cx);
        });
        // The drain is spawned but has not run; the lag arrives first.
        fake.lag(1);
        cx.run_until_parked();

        assert_eq!(rig.raw("k", cx), Some(json!(1)));
        assert_eq!(rig.changed(), ["k"], "the echo of the drain adds nothing");
        assert!(pending_is_empty(&rig, cx));
    }

    #[gpui::test]
    fn the_echo_of_a_delete_is_swallowed(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!(1))]);
        let rig = rig(&fake, cx);
        rig.set_raw("k", Value::Null, cx);
        settle(cx);

        assert_eq!(rig.raw("k", cx), None);
        assert_eq!(rig.changed(), ["k"]);
    }

    #[gpui::test]
    fn a_foreign_change_of_another_key_is_applied_and_emitted(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.foreign_change("frecency.enabled", json!(false));
        cx.run_until_parked();
        assert_eq!(rig.raw("frecency.enabled", cx), Some(json!(false)));
        assert_eq!(rig.changed(), ["frecency.enabled"]);
    }

    #[gpui::test]
    fn a_foreign_change_of_a_queued_key_loses_to_our_queued_value(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.set_raw("mascotMode", json!("off"), cx);
        fake.foreign_change("mascotMode", json!("center"));
        cx.run_until_parked();
        assert_eq!(rig.raw("mascotMode", cx), Some(json!("off")));

        settle(cx);
        assert_eq!(fake.stored("mascotMode"), Some(json!("off")));
        assert_eq!(rig.raw("mascotMode", cx), Some(json!("off")));
    }

    #[gpui::test]
    fn a_hundred_rapid_writes_end_on_the_last_value_with_few_saves(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        for value in 1..=100 {
            rig.set_raw("websiteMetadata.cacheTtlDays", json!(value), cx);
            if value == 50 {
                // A drain in the middle of the burst.
                settle(cx);
            }
        }
        settle(cx);
        assert_eq!(
            fake.stored("websiteMetadata.cacheTtlDays"),
            Some(json!(100))
        );
        assert_eq!(
            rig.raw("websiteMetadata.cacheTtlDays", cx),
            Some(json!(100))
        );
        assert_eq!(fake.writes().len(), 2);
    }

    #[gpui::test]
    fn a_set_during_a_running_drain_is_written_after_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("a", json!(1), cx);
            model.flush(cx);
            assert!(model.drain.is_some());
            // The drain is spawned but has not run: a second key arrives.
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
        });
        cx.run_until_parked();
        assert_eq!(
            fake.writes(),
            [
                vec![("a".to_owned(), json!(1))],
                vec![("b".to_owned(), json!(2))],
            ]
        );
    }

    #[gpui::test]
    fn a_failed_save_keeps_the_mirror_and_emits_the_event_only(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("frecency.enabled", json!(true))]);
        fake.fail_saves();
        let rig = rig(&fake, cx);

        rig.model
            .update(cx, |model, cx| model.set::<FrecencyEnabled>(false, cx));
        settle(cx);

        assert!(
            !rig.model
                .read_with(cx, |model, _| model.get::<FrecencyEnabled>())
        );
        assert_eq!(rig.changed(), ["frecency.enabled"]);
        assert_eq!(rig.failed().len(), 1);
        assert_eq!(rig.failed()[0].keys, ["frecency.enabled"]);
        assert_eq!(rig.failed()[0].error.detail().as_deref(), Some("disk full"));
    }

    #[gpui::test]
    fn a_write_the_pool_lost_fails_with_the_background_task_text(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("frecency.enabled", json!(true))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);

        rig.model
            .update(cx, |model, cx| model.set::<FrecencyEnabled>(false, cx));
        settle(cx);

        assert_eq!(rig.failed().len(), 1);
        assert_eq!(rig.failed()[0].error.message, "Could not save the settings");
        assert_eq!(
            rig.failed()[0].error.to_string(),
            "Could not save the settings: a background task failed"
        );
    }

    #[gpui::test]
    fn flush_writes_without_waiting_for_the_quiet_period(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.set_raw("controlChannel.enabled", json!(true), cx);
        rig.model.update(cx, |model, cx| model.flush(cx));
        cx.run_until_parked();
        assert_eq!(fake.stored("controlChannel.enabled"), Some(json!(true)));
    }

    /// An empty window the registry can open and close, as the settings
    /// window is.
    struct Blank;

    impl gpui::Render for Blank {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut Context<Self>,
        ) -> impl gpui::IntoElement {
            gpui::Empty
        }
    }

    impl WindowSpec for Blank {
        const ID: WindowId = WindowId::Settings;
        const PRESENTATION: Presentation = Presentation::Activate;
        type Params = ();

        fn params(request: OpenRequest) -> Option<Self::Params> {
            matches!(request, OpenRequest::Settings { .. }).then_some(())
        }
        fn options(_: &Self::Params, _: &gpui::App) -> gpui::WindowOptions {
            gpui::WindowOptions::default()
        }
        fn build(_: Self::Params, _: &mut gpui::Window, _: &mut Context<Self>) -> Self {
            Self
        }
        fn reopen(&mut self, _: Self::Params, _: &mut gpui::Window, _: &mut Context<Self>) {}
        fn snapshot(&self, _: &gpui::App) -> serde_json::Value {
            serde_json::Value::Null
        }
    }

    #[gpui::test]
    fn a_closing_window_writes_without_waiting_for_the_quiet_period(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        cx.update(|cx| {
            registry::register::<Blank>(cx);
            registry::open(OpenRequest::Settings { section: None }, cx).expect("the window opens");
        });
        rig.set_raw("gadgets.calculator.historyEnabled", json!(false), cx);

        cx.update(|cx| registry::force_close(WindowId::Settings, cx));
        cx.run_until_parked();

        assert_eq!(
            fake.stored("gadgets.calculator.historyEnabled"),
            Some(json!(false))
        );
    }

    #[gpui::test]
    fn flush_blocking_writes_the_queue_on_the_calling_thread(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.set_raw("controlChannel.enabled", json!(true), cx);
        let result = rig.model.update(cx, |model, _| model.flush_blocking());
        assert_eq!(result, Ok(()));
        assert_eq!(fake.stored("controlChannel.enabled"), Some(json!(true)));
        // The echo of that write is still swallowed.
        cx.run_until_parked();
        assert_eq!(rig.changed(), ["controlChannel.enabled"]);
    }

    #[gpui::test]
    fn an_unset_option_removes_the_key(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("updates.skippedVersion", json!("0.17.0"))]);
        let rig = rig(&fake, cx);
        rig.model
            .update(cx, |model, cx| model.set::<UpdatesSkippedVersion>(None, cx));
        settle(cx);
        assert_eq!(fake.stored("updates.skippedVersion"), None);
        assert_eq!(
            rig.model
                .read_with(cx, |model, _| model.get::<UpdatesSkippedVersion>()),
            None
        );
    }

    #[gpui::test]
    fn a_wrong_typed_value_reads_as_the_default(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("frecency.enabled", json!("yes"))]);
        let rig = rig(&fake, cx);
        assert!(
            rig.model
                .read_with(cx, |model, _| model.get::<FrecencyEnabled>())
        );
    }

    #[gpui::test]
    fn a_lag_reloads_every_entry_and_announces_the_differences(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("a", json!(1)), ("b", json!(1))]);
        let rig = rig(&fake, cx);
        fake.set_silently("b", json!(2));
        fake.set_silently("c", json!(3));
        fake.lag(4);
        cx.run_until_parked();
        assert_eq!(rig.raw("b", cx), Some(json!(2)));
        assert_eq!(rig.raw("c", cx), Some(json!(3)));
        assert_eq!(rig.changed(), ["b", "c"]);
    }

    #[gpui::test]
    fn the_pump_ends_with_the_model(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        cx.run_until_parked();
        assert_eq!(fake.listening(), 1);
        drop(rig);
        // GPUI releases a dropped entity when it next flushes its effects.
        cx.update(|_| {});
        cx.run_until_parked();
        assert_eq!(fake.listening(), 0);
    }

    // ---- a failed save is state, not only an event ----

    #[gpui::test]
    fn a_failed_drain_leaves_the_failure_readable(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        assert_eq!(rig.failure(cx), None);
        fake.fail_saves();

        rig.set_raw("frecency.enabled", json!(false), cx);
        settle(cx);

        let failure = rig.failure(cx).expect("the failed save is kept");
        assert_eq!(
            failure.to_string(),
            "Could not save the settings: disk full"
        );
        assert_eq!(rig.saved(), 0);
    }

    #[gpui::test]
    fn a_later_successful_drain_clears_the_failure_and_says_so(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        fake.heal_saves();

        rig.set_raw("b", json!(2), cx);
        settle(cx);

        assert_eq!(rig.failure(cx), None);
        assert_eq!(rig.saved(), 1);
        rig.set_raw("c", json!(3), cx);
        settle(cx);
        assert_eq!(rig.saved(), 1, "an ordinary save says nothing");
    }

    #[gpui::test]
    fn a_save_without_an_earlier_failure_announces_no_saved(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        assert_eq!(rig.saved(), 0);
        assert_eq!(rig.failure(cx), None);
    }

    #[gpui::test]
    fn retry_saves_again_with_an_empty_write_and_clears_the_failure(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        fake.heal_saves();

        rig.model.update(cx, |model, cx| model.retry_save(cx));
        cx.run_until_parked();

        assert_eq!(rig.failure(cx), None);
        assert_eq!(rig.saved(), 1);
        assert_eq!(fake.writes().last(), Some(&Vec::new()));
        assert_eq!(fake.writes().len(), 2);
    }

    #[gpui::test]
    fn a_retry_that_fails_again_keeps_the_failure_and_stops_after_one_attempt(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);

        rig.model.update(cx, |model, cx| model.retry_save(cx));
        settle(cx);

        assert!(rig.failure(cx).is_some());
        assert_eq!(fake.writes().len(), 2, "one attempt per Retry");
        assert_eq!(rig.failed().len(), 2);
    }

    #[gpui::test]
    fn a_retry_without_a_failure_writes_nothing(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| model.retry_save(cx));
        settle(cx);
        assert!(fake.writes().is_empty());
    }

    #[gpui::test]
    fn a_retry_pressed_during_a_running_drain_runs_once_that_drain_ends(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        // The next drain fails, and the disk is back right after it.
        fake.after_next_write(|fake| fake.heal_saves());
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            assert!(model.drain.is_some());
            model.retry_save(cx);
        });
        cx.run_until_parked();

        assert_eq!(rig.failure(cx), None);
        assert_eq!(fake.writes().last(), Some(&Vec::new()));
        assert_eq!(rig.saved(), 1);
    }

    // ---- the state a window shows of a Retry ----

    fn save_state(rig: &Rig, cx: &mut TestAppContext) -> SaveState {
        rig.model.read_with(cx, |model, _| model.save_state())
    }

    /// A failed save of `a`, its drain run on the `Deferred` pool.
    fn failed_on_deferred(fake: &Arc<FakeSettings>, cx: &mut TestAppContext) -> Rig {
        let rig = rig_on(fake, BlockingPool::Deferred, cx);
        fake.fail_saves();
        rig.model.update(cx, |model, cx| {
            model.set_raw("a", json!(1), cx);
            model.flush(cx);
        });
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();
        rig
    }

    #[gpui::test]
    fn a_retry_runs_until_its_write_ends_and_counts_when_it_fails(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        let failed = save_state(&rig, cx);
        assert!(!failed.retrying);
        assert_eq!(failed.alerts, 0);
        // Each failed write is an error of its own with the same text.
        let message = |save: &SaveState| save.failure.as_ref().map(ToString::to_string);

        for attempt in 1..=2 {
            rig.model.update(cx, |model, cx| model.retry_save(cx));
            cx.run_until_parked();
            let running = save_state(&rig, cx);
            assert!(running.retrying, "attempt {attempt} runs");
            assert_eq!(message(&running), message(&failed), "the failure stays");

            crate::bridge::call::run_deferred_jobs();
            cx.run_until_parked();
            let after = save_state(&rig, cx);
            assert!(!after.retrying, "attempt {attempt} ended");
            assert_eq!(after.alerts, attempt, "each failed Retry counts");
            assert_eq!(message(&after), message(&failed));
        }
    }

    #[gpui::test]
    fn a_retry_that_succeeds_ends_without_counting(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        fake.heal_saves();

        rig.model.update(cx, |model, cx| model.retry_save(cx));
        assert!(save_state(&rig, cx).retrying);
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();

        assert_eq!(save_state(&rig, cx), SaveState::default());
    }

    #[gpui::test]
    fn a_retry_pressed_during_a_drain_runs_through_the_attempt_after_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            model.retry_save(cx);
        });
        assert!(save_state(&rig, cx).retrying);

        // The running drain fails, and the Retry's own attempt starts.
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();
        let between = save_state(&rig, cx);
        assert!(between.retrying, "the Retry's attempt has not run");
        assert_eq!(between.alerts, 0);

        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();
        let after = save_state(&rig, cx);
        assert!(!after.retrying);
        assert_eq!(after.alerts, 1, "one Retry, one failure");
        assert_eq!(fake.writes().len(), 3);
    }

    #[gpui::test]
    fn a_retry_pressed_during_a_drain_that_succeeds_ends_with_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        fake.heal_saves();
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            model.retry_save(cx);
        });
        assert!(save_state(&rig, cx).retrying);

        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();

        assert_eq!(save_state(&rig, cx), SaveState::default());
        assert_eq!(fake.writes().len(), 2, "the save made the Retry moot");
    }

    #[gpui::test]
    fn the_quit_write_ends_a_running_retry(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        rig.model.update(cx, |model, cx| model.retry_save(cx));
        assert!(save_state(&rig, cx).retrying);

        rig.model.update(cx, |model, _| {
            model.flush_blocking().expect_err("the disk is still full");
        });

        assert!(!save_state(&rig, cx).retrying);
    }

    #[gpui::test]
    fn a_retry_tells_the_observers_that_it_runs_and_that_it_ended(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let _observer = cx.update(|cx| {
            let seen = seen.clone();
            cx.observe(&rig.model, move |model, cx| {
                seen.borrow_mut().push(model.read(cx).save_state().retrying);
            })
        });

        rig.model.update(cx, |model, cx| model.retry_save(cx));
        cx.run_until_parked();
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();

        // The failure is the same as before, so only the Retry's own state
        // changes tell a window to draw again.
        assert_eq!(*seen.borrow(), [true, false]);
    }

    // ---- announcing a failure that shows again ----

    /// Times on the test clock, counted from where the clock stood when the
    /// test started. The model reads the clock when a drain ends, so a change
    /// is timed by the end of its drain, a quiet period after the set.
    struct Clock {
        start: std::time::Instant,
    }

    impl Clock {
        fn start(cx: &mut TestAppContext) -> Self {
            Self {
                start: cx.executor().now(),
            }
        }

        fn advance_to(&self, at: Duration, cx: &mut TestAppContext) {
            let now = cx.executor().now();
            let wait = (self.start + at)
                .checked_duration_since(now)
                .expect("the test's times go forward");
            cx.executor().advance_clock(wait);
        }

        /// Sets `key` to `value` so that its drain ends at `at`. One set per
        /// drain: a second set would restart the quiet period.
        fn change_at(
            &self,
            rig: &Rig,
            at: Duration,
            key: &str,
            value: Value,
            cx: &mut TestAppContext,
        ) {
            self.advance_to(at - QUIET_PERIOD, cx);
            rig.set_raw(key, value, cx);
            settle(cx);
        }
    }

    fn alerts(rig: &Rig, cx: &mut TestAppContext) -> u64 {
        save_state(rig, cx).alerts
    }

    /// A rig whose saves fail, and the time its first failure ended.
    fn failing_from_t0(
        fake: &Arc<FakeSettings>,
        clock: &Clock,
        cx: &mut TestAppContext,
    ) -> (Rig, Duration) {
        let rig = rig(fake, cx);
        fake.fail_saves();
        let t0 = QUIET_PERIOD;
        clock.change_at(&rig, t0, "a", json!(1), cx);
        assert!(rig.failure(cx).is_some());
        assert_eq!(alerts(&rig, cx), 0, "appearing is the first announcement");
        (rig, t0)
    }

    #[gpui::test]
    fn an_ordinary_save_that_fails_again_after_the_interval_is_announced_again(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let (rig, t0) = failing_from_t0(&fake, &clock, cx);

        clock.change_at(&rig, t0 + REALERT_AFTER, "b", json!(1), cx);

        assert_eq!(alerts(&rig, cx), 1);
    }

    #[gpui::test]
    fn ordinary_saves_that_fail_again_within_the_interval_are_announced_once(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let (rig, t0) = failing_from_t0(&fake, &clock, cx);
        let seconds = Duration::from_secs;

        for (step, key) in [(7, "b"), (14, "c"), (21, "d"), (28, "e")] {
            clock.change_at(&rig, t0 + seconds(step), key, json!(1), cx);
            assert_eq!(alerts(&rig, cx), 0, "{step} s after the first failure");
        }
        clock.change_at(&rig, t0 + seconds(30), "f", json!(1), cx);
        assert_eq!(alerts(&rig, cx), 1, "30 s after the first failure");
        for (step, key) in [(31, "g"), (32, "h")] {
            clock.change_at(&rig, t0 + seconds(step), key, json!(1), cx);
            assert_eq!(alerts(&rig, cx), 1, "{step} s after the first failure");
        }
    }

    #[gpui::test]
    fn the_interval_starts_at_the_first_failure(cx: &mut TestAppContext) {
        // Two rigs, since the second change of one rig cannot end a
        // millisecond after the first: its set starts a quiet period.
        for (after, expected) in [
            (REALERT_AFTER - Duration::from_millis(1), 0),
            (REALERT_AFTER, 1),
        ] {
            let fake = FakeSettings::new([]);
            let clock = Clock::start(cx);
            let (rig, t0) = failing_from_t0(&fake, &clock, cx);

            clock.change_at(&rig, t0 + after, "b", json!(1), cx);

            assert_eq!(
                alerts(&rig, cx),
                expected,
                "{after:?} after the first failure"
            );
        }
    }

    #[gpui::test]
    fn the_interval_restarts_with_a_failed_retry(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let (rig, t0) = failing_from_t0(&fake, &clock, cx);
        let seconds = Duration::from_secs;

        clock.advance_to(t0 + seconds(30), cx);
        rig.model.update(cx, |model, cx| model.retry_save(cx));
        cx.run_until_parked();
        assert_eq!(alerts(&rig, cx), 1, "the failed Retry");
        clock.change_at(&rig, t0 + seconds(31), "b", json!(1), cx);
        assert_eq!(alerts(&rig, cx), 1, "1 s after the failed Retry");
        clock.change_at(&rig, t0 + seconds(60), "c", json!(1), cx);
        assert_eq!(alerts(&rig, cx), 2, "30 s after the failed Retry");
    }

    #[gpui::test]
    fn a_save_that_works_forgets_the_interval(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let (rig, t0) = failing_from_t0(&fake, &clock, cx);
        let seconds = Duration::from_secs;
        fake.heal_saves();
        clock.change_at(&rig, t0 + seconds(10), "b", json!(1), cx);
        assert!(rig.failure(cx).is_none());
        fake.fail_saves();

        // A new first failure, which starts the interval again.
        clock.change_at(&rig, t0 + seconds(20), "c", json!(1), cx);
        clock.change_at(&rig, t0 + seconds(35), "d", json!(1), cx);
        assert_eq!(alerts(&rig, cx), 0, "15 s after the new first failure");
        clock.change_at(&rig, t0 + seconds(50), "e", json!(1), cx);
        assert_eq!(alerts(&rig, cx), 1, "30 s after the new first failure");
    }

    #[gpui::test]
    fn a_drain_that_fails_while_a_retry_waits_is_not_announced_on_its_own(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = failed_on_deferred(&fake, cx);
        cx.executor().advance_clock(REALERT_AFTER);
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            model.retry_save(cx);
        });

        // The running drain fails while the Retry waits for its own attempt.
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();
        let between = save_state(&rig, cx);
        assert!(between.retrying);
        assert_eq!(between.alerts, 0, "the Retry's end is announced instead");

        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();
        assert_eq!(alerts(&rig, cx), 1, "the failed Retry");
    }

    #[gpui::test]
    fn an_alert_for_the_same_error_tells_the_observers(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let clock = Clock::start(cx);
        let rig = rig(&fake, cx);
        // Without a cause every failed save is the same error, so the
        // failure itself changes nothing a window would draw again for.
        fake.fail_saves_without_cause();
        let t0 = QUIET_PERIOD;
        clock.change_at(&rig, t0, "a", json!(1), cx);
        let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
        let _observer = cx.update(|cx| {
            let seen = seen.clone();
            cx.observe(&rig.model, move |model, cx| {
                seen.borrow_mut().push(model.read(cx).save_state().alerts);
            })
        });

        clock.change_at(&rig, t0 + REALERT_AFTER, "b", json!(1), cx);

        assert_eq!(seen.borrow().last(), Some(&1), "seen: {:?}", seen.borrow());
    }

    #[gpui::test]
    fn a_window_closing_does_not_retry_a_failed_save(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);

        rig.model.update(cx, |model, cx| model.flush(cx));
        settle(cx);

        assert_eq!(fake.writes().len(), 1);
    }

    #[gpui::test]
    fn flush_blocking_retries_after_a_failed_drain(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        fake.heal_saves();

        let result = rig.model.update(cx, |model, _| model.flush_blocking());

        assert!(result.is_ok());
        assert_eq!(fake.writes().len(), 2, "the quit saves the kept values");
        assert_eq!(rig.failure(cx), None);
    }

    #[gpui::test]
    fn flush_blocking_reports_a_disk_that_stays_broken(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);

        let result = rig.model.update(cx, |model, _| model.flush_blocking());

        assert!(result.is_err());
        assert!(rig.failure(cx).is_some());
    }

    #[gpui::test]
    fn flush_blocking_writes_the_values_of_a_drain_that_has_not_run_yet(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("a", json!(1), cx);
            model.flush(cx);
            // The drain is spawned, the queue is empty, nothing written.
            assert!(fake.writes().is_empty());
            model.flush_blocking().expect("saves");
        });
        assert_eq!(
            fake.stored("a"),
            Some(json!(1)),
            "the quit does not leave the value to a job that may never run"
        );
    }

    #[gpui::test]
    fn a_drain_that_runs_after_the_quit_does_not_write_over_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        // The job runs after the quit even though the model dropped the
        // task that awaits it, as core's pool runs a job it has not
        // started yet.
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!("v1"), cx);
            model.flush(cx);
            model.set_raw("k", json!("v2"), cx);
            model.flush_blocking().expect("saves");
        });
        crate::bridge::call::run_deferred_jobs();
        cx.run_until_parked();

        assert_eq!(fake.stored("k"), Some(json!("v2")));
        assert_eq!(
            fake.writes(),
            [vec![("k".to_owned(), json!("v2"))]],
            "the late drain writes nothing"
        );
    }

    #[gpui::test]
    fn the_quit_writes_the_values_of_a_lost_drain_that_has_not_ended_yet(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!(1), cx);
            model.flush(cx);
            model.flush_blocking().expect("saves");
        });
        assert_eq!(fake.stored("k"), Some(json!(1)));
    }

    #[gpui::test]
    fn a_quit_leaves_no_retry_behind(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            // A Retry waits for the running drain, which the quit drops.
            model.retry_save(cx);
        });
        fake.heal_saves();
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");
        cx.run_until_parked();
        let before = fake.writes().len();

        // A later drain that fails must not start the Retry from before
        // the quit as well.
        fake.fail_saves();
        rig.set_raw("c", json!(3), cx);
        settle(cx);

        assert_eq!(fake.writes().len(), before + 1, "the drain alone");
    }

    // =========================================================
    // Quit after a drain job that has written
    // =========================================================

    /// Starts a drain of `key = value` on the `Deferred` pool and runs its
    /// job, so the store holds the value while the model has not yet
    /// handled the job's completion.
    fn drain_whose_job_ran(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
        rig.model.update(cx, |model, cx| {
            model.set_raw(key, value, cx);
            model.flush(cx);
        });
        crate::bridge::call::run_deferred_jobs();
    }

    fn quit(rig: &Rig, cx: &mut TestAppContext) -> Result<(), PortError> {
        rig.model.update(cx, |model, _| model.flush_blocking())
    }

    #[gpui::test]
    fn a_quit_after_the_drain_saved_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        fake.foreign_change("k", json!("B"));

        quit(&rig, cx).expect("saves");

        assert_eq!(
            fake.stored("k"),
            Some(json!("B")),
            "the quit does not put the drain's older value back"
        );
    }

    #[gpui::test]
    fn a_quit_after_the_drain_saved_writes_only_the_queue(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        rig.set_raw("c", json!(1), cx);

        quit(&rig, cx).expect("saves");

        assert_eq!(
            fake.writes().last(),
            Some(&vec![("c".to_owned(), json!(1))]),
            "the drain's value is on disk already"
        );
    }

    #[gpui::test]
    fn a_quit_after_the_drain_saved_still_awaits_the_echo_of_its_values(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        fake.foreign_change("k", json!("B"));
        rig.set_raw("k", json!("C"), cx);
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let record = seen.clone();
        let _subscription = cx.update(|cx| {
            cx.subscribe(&rig.model, move |model, _: &SettingChanged, cx| {
                let value = model.read(cx).get_raw("k").cloned();
                record.lock().expect("no panics while held").push(value);
            })
        });

        quit(&rig, cx).expect("saves");
        cx.run_until_parked();

        // The job's echo (A) is ours and changes nothing; the write from
        // elsewhere (B) shows; our newest value (C) ends it. An echo that
        // is no longer awaited would show A first.
        assert_eq!(
            *seen.lock().expect("no panics while held"),
            [Some(json!("B")), Some(json!("C"))]
        );
        assert!(pending_is_empty(&rig, cx));
    }

    #[gpui::test]
    fn a_quit_after_a_failed_save_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        fake.fail_saves();
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        fake.heal_saves();
        fake.foreign_change("k", json!("B"));
        assert!(rig.failure(cx).is_none(), "the completion has not run");

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
    }

    #[gpui::test]
    fn a_quit_after_a_failed_save_saves_the_store_again(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        fake.fail_saves();
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        fake.heal_saves();
        assert!(rig.failure(cx).is_none(), "the completion has not run");

        quit(&rig, cx).expect("saves");

        assert_eq!(
            fake.writes().last(),
            Some(&Vec::new()),
            "an empty write saves the whole store, which holds the failed value"
        );
        assert!(rig.failure(cx).is_none());
    }

    #[gpui::test]
    fn a_quit_after_a_second_failed_save_keeps_a_write_from_elsewhere(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        fake.fail_saves();
        drain_whose_job_ran(&rig, "a", json!(1), cx);
        cx.run_until_parked();
        assert!(rig.failure(cx).is_some(), "the first failure stands");
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        fake.heal_saves();
        fake.foreign_change("k", json!("B"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert_eq!(fake.writes().last(), Some(&Vec::new()));
        assert!(rig.failure(cx).is_none());
    }

    #[gpui::test]
    fn a_quit_after_a_retry_that_saved_writes_nothing_more(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        fake.fail_saves();
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        cx.run_until_parked();
        assert!(rig.failure(cx).is_some());
        fake.heal_saves();
        rig.model.update(cx, |model, cx| model.retry_save(cx));
        crate::bridge::call::run_deferred_jobs();
        let before = fake.writes().len();

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.writes().len(), before, "the retry saved the store");
        assert!(rig.failure(cx).is_none());
    }

    #[gpui::test]
    fn a_quit_while_the_next_drain_has_not_run_writes_its_values(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k1", json!(1), cx);
        cx.run_until_parked();
        rig.model.update(cx, |model, cx| {
            model.set_raw("k2", json!(2), cx);
            model.flush(cx);
        });

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k2"), Some(json!(2)));
        assert_eq!(
            fake.writes().last(),
            Some(&vec![("k2".to_owned(), json!(2))])
        );
    }

    #[gpui::test]
    fn the_late_job_of_an_earlier_drain_does_not_vouch_for_the_running_one(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k1", json!(1), cx);
        cx.run_until_parked();
        rig.model.update(cx, |model, cx| {
            model.set_raw("k2", json!(2), cx);
            model.flush(cx);
            // What a job of drain 1 does when it runs after its drain was
            // given up: it records its outcome under its own number.
            let mut state = lock_state(&model.write_state);
            state.job_drain = model.drain_count - 1;
            state.job = JobOutcome::Saved;
        });

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k2"), Some(json!(2)));
    }

    #[gpui::test]
    fn a_second_quit_after_a_failed_one_still_saves(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_ran(&rig, "k", json!("A"), cx);
        cx.run_until_parked();
        fake.fail_saves();
        rig.set_raw("c", json!(1), cx);
        quit(&rig, cx).expect_err("the disk is broken");
        let before = fake.writes().len();

        quit(&rig, cx).expect_err("the disk is still broken");

        assert_eq!(
            fake.writes().len(),
            before + 1,
            "the outcome of the finished drain is not read"
        );
        assert!(rig.failure(cx).is_some());
    }

    #[gpui::test]
    fn a_lost_drain_keeps_the_echo_of_an_earlier_write_apart(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!("v1"), cx);
            let _written = model.take_queue();
            // The earlier drain's job wrote v1, so the store holds it when
            // the next drain is handed out.
            fake.set_silently("k", json!("v1"));
            model.set_raw("k", json!("v2"), cx);
            let lost = model.take_queue();
            model.drain_finished(
                lost,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });
        // The echo of the earlier write arrives after the lost drain.
        fake.foreign_change("k", json!("v1"));
        cx.run_until_parked();

        assert_eq!(rig.raw("k", cx), Some(json!("v2")), "our newer value stays");
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");
        assert_eq!(fake.stored("k"), Some(json!("v2")));
    }

    #[gpui::test]
    fn a_value_from_elsewhere_during_a_lost_drain_is_not_sent_as_ours(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        let lost = rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!(1), cx);
            model.take_queue()
        });
        fake.foreign_change("k", json!(2));
        cx.run_until_parked();
        // A newer value is on its way through the pump.
        fake.set_silently("k", json!(3));
        rig.model.update(cx, |model, cx| {
            model.drain_finished(
                lost,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });

        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");

        assert_eq!(fake.stored("k"), Some(json!(3)));
    }

    #[gpui::test]
    fn a_retry_during_a_drain_that_fails_again_makes_one_more_attempt(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            model.retry_save(cx);
        });
        cx.run_until_parked();

        assert_eq!(fake.writes().len(), 3, "first, the drain, one retry");
        assert!(rig.failure(cx).is_some());
    }

    #[gpui::test]
    fn a_retry_during_a_drain_that_succeeds_makes_no_extra_write(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        fake.fail_saves();
        rig.set_raw("a", json!(1), cx);
        settle(cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("b", json!(2), cx);
            model.flush(cx);
            model.retry_save(cx);
        });
        fake.heal_saves();
        cx.run_until_parked();

        assert_eq!(fake.writes().len(), 2, "the drain alone");
        assert_eq!(rig.failure(cx), None);
    }

    #[gpui::test]
    fn the_values_of_a_lost_drain_are_written_by_the_next_blocking_flush(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.set_raw("k", json!(1), cx);
        settle(cx);
        assert!(fake.writes().is_empty(), "the job never reached the store");
        assert_eq!(rig.failed().len(), 1, "one attempt, no restart loop");

        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");

        assert_eq!(fake.writes(), [vec![("k".to_owned(), json!(1))]]);
    }

    #[gpui::test]
    fn a_newer_value_of_ours_replaces_the_lost_one(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.set_raw("k", json!("v1"), cx);
        settle(cx);

        rig.set_raw("k", json!("v2"), cx);
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");

        assert_eq!(fake.writes(), [vec![("k".to_owned(), json!("v2"))]]);
    }

    #[gpui::test]
    fn a_change_from_elsewhere_wins_over_the_value_of_a_lost_drain(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.set_raw("k", json!(1), cx);
        settle(cx);

        fake.foreign_change("k", json!(2));
        cx.run_until_parked();
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");

        assert_eq!(fake.stored("k"), Some(json!(2)));
        assert_eq!(rig.raw("k", cx), Some(json!(2)));
    }

    #[gpui::test]
    fn a_reload_drops_the_values_of_a_lost_drain_and_the_store_wins(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.set_raw("k", json!(1), cx);
        settle(cx);

        fake.lag(1);
        cx.run_until_parked();
        rig.model
            .update(cx, |model, _| model.flush_blocking())
            .expect("saves");

        assert_eq!(rig.raw("k", cx), None);
        assert_eq!(fake.stored("k"), None);
    }

    #[gpui::test]
    fn the_restart_after_a_lost_drain_carries_its_values(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("a", json!(1), cx);
            let batch = model.take_queue();
            model.set_raw("b", json!(2), cx);
            model.drain_finished(
                batch,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });
        cx.run_until_parked();

        let failed = rig.failed();
        assert_eq!(failed.len(), 2);
        assert_eq!(failed[1].keys, ["a", "b"]);
    }

    // =========================================================
    // Quit after a lost drain, with a write from elsewhere that the
    // model has not heard of yet
    // =========================================================

    /// Hands `key = value` to a drain whose job is lost, and lets the model
    /// end it: the value waits in `unsent`.
    fn lose_drain(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
        rig.set_raw(key, value, cx);
        settle(cx);
    }

    /// Whether any write to the store carried `key`.
    fn wrote(fake: &FakeSettings, key: &str) -> bool {
        fake.writes()
            .iter()
            .flatten()
            .any(|(written, _)| written == key)
    }

    #[gpui::test]
    fn a_quit_keeps_a_newer_write_from_elsewhere_over_the_value_of_a_lost_drain(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        // Stored by the update machine, say; its announcement has not
        // reached the model.
        fake.set_silently("k", json!("B"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    }

    #[gpui::test]
    fn a_quit_writes_the_value_of_a_lost_drain_the_store_never_got(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("A")));
    }

    #[gpui::test]
    fn a_quit_accepts_a_lost_drain_whose_value_the_store_holds_already(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        // The job set the value and died in the save.
        fake.set_silently("k", json!("A"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("A")));
        assert_eq!(rig.failure(cx), None);
    }

    #[gpui::test]
    fn a_quit_judges_each_key_of_a_lost_drain_on_its_own(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("a", json!("O")), ("b", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.set_raw("a", json!("A"), cx);
        rig.set_raw("b", json!("B"), cx);
        settle(cx);
        fake.set_silently("a", json!("elsewhere"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("a"), Some(json!("elsewhere")));
        assert_eq!(fake.stored("b"), Some(json!("B")));
    }

    #[gpui::test]
    fn a_quit_keeps_a_value_from_elsewhere_over_the_lost_removal_of_a_key(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!("X"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", Value::Null, cx);
        fake.set_silently("k", json!("Y"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("Y")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    }

    #[gpui::test]
    fn a_quit_keeps_a_removal_from_elsewhere_over_the_value_of_a_lost_drain(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("X"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        fake.remove_silently("k");

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), None);
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    }

    #[gpui::test]
    fn a_value_set_again_after_a_lost_drain_gets_the_baseline_of_its_own_drain(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        fake.set_silently("k", json!("B"));
        // A newer change of the user replaces the lost value; its drain
        // is lost as well. The store held B when it was handed out.
        lose_drain(&rig, "k", json!("C"), cx);

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("C")));
    }

    #[gpui::test]
    fn a_lost_value_keeps_its_baseline_when_a_later_drain_carries_it_again(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        fake.set_silently("k", json!("B"));
        // Another key's change starts a drain that carries k = A again
        // and is lost too.
        lose_drain(&rig, "m", json!(1), cx);

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
        assert_eq!(fake.stored("m"), Some(json!(1)));
    }

    /// A drain whose job entered `port.write` and died there, before the
    /// model heard of it.
    fn drain_whose_job_died_in_the_write(rig: &Rig, fake: &FakeSettings, cx: &mut TestAppContext) {
        fake.before_next_write(|_| panic!("the job dies inside the write"));
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!("A"), cx);
            model.flush(cx);
        });
        let ran = std::panic::catch_unwind(crate::bridge::call::run_deferred_jobs);
        assert!(ran.is_err(), "the job panics");
    }

    #[gpui::test]
    fn a_quit_keeps_a_newer_write_from_elsewhere_over_a_job_that_died_in_the_write(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_died_in_the_write(&rig, &fake, cx);
        fake.set_silently("k", json!("B"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
    }

    #[gpui::test]
    fn a_quit_writes_the_value_of_a_job_that_died_before_the_store_got_it(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_died_in_the_write(&rig, &fake, cx);

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("A")));
    }

    #[gpui::test]
    fn a_quit_saves_the_store_after_a_job_died_in_the_write_when_every_value_is_stale(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        drain_whose_job_died_in_the_write(&rig, &fake, cx);
        fake.set_silently("k", json!("B"));

        quit(&rig, cx).expect("saves");

        // The dead job may have set values in memory and died in the save,
        // so the quit saves the store although it has nothing to carry.
        assert_eq!(fake.writes(), [Vec::<(String, Value)>::new()]);
    }

    #[gpui::test]
    fn a_quit_writes_again_the_value_of_a_job_that_died_after_the_store_got_it(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Deferred, cx);
        fake.after_next_write(|_| panic!("the job dies in the save"));
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!("A"), cx);
            model.flush(cx);
        });
        let ran = std::panic::catch_unwind(crate::bridge::call::run_deferred_jobs);
        assert!(ran.is_err(), "the job panics");

        quit(&rig, cx).expect("saves");

        assert_eq!(
            fake.writes(),
            [
                vec![("k".to_owned(), json!("A"))],
                vec![("k".to_owned(), json!("A"))]
            ],
            "the job's write, then the quit's"
        );
        assert_eq!(rig.failure(cx), None);
    }

    /// Loses the drain of `key = value` the way a panicking job does and
    /// lets the model end it.
    fn lose_drain_directly(rig: &Rig, key: &str, value: Value, cx: &mut TestAppContext) {
        rig.model.update(cx, |model, cx| {
            model.set_raw(key, value, cx);
            let batch = model.take_queue();
            model.drain_finished(
                batch,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });
    }

    #[gpui::test]
    fn a_later_drain_does_not_carry_a_lost_value_over_a_newer_write_from_elsewhere(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig(&fake, cx);
        lose_drain_directly(&rig, "k", json!("A"), cx);
        fake.set_silently("k", json!("B"));

        rig.set_raw("m", json!(1), cx);
        settle(cx);

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
        assert_eq!(fake.stored("m"), Some(json!(1)));
    }

    #[gpui::test]
    fn a_later_drain_still_carries_a_lost_value_the_store_never_got(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig(&fake, cx);
        lose_drain_directly(&rig, "k", json!("A"), cx);

        rig.set_raw("m", json!(1), cx);
        settle(cx);

        assert_eq!(fake.stored("k"), Some(json!("A")));
    }

    #[gpui::test]
    fn a_quit_keeps_a_write_from_elsewhere_over_a_lost_value_a_waiting_job_carries(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("m", json!(1), cx);
            // The drain carries k = A again and its job has not run.
            model.flush(cx);
        });
        fake.set_silently("k", json!("B"));

        quit(&rig, cx).expect("saves");

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert!(!wrote(&fake, "k"), "{:?}", fake.writes());
        assert_eq!(fake.stored("m"), Some(json!(1)));
    }

    #[gpui::test]
    fn a_quit_writes_a_fresh_value_whose_job_has_not_run_over_a_write_from_elsewhere(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("k", json!("A"), cx);
            model.flush(cx);
        });
        fake.set_silently("k", json!("B"));

        quit(&rig, cx).expect("saves");

        // The user's latest value wins over what is stored, as the queue
        // does at quit; only a job that died inside the write is judged
        // against the store.
        assert_eq!(fake.stored("k"), Some(json!("A")));
    }

    #[gpui::test]
    fn a_quit_right_after_a_drain_carried_a_lost_value_keeps_the_write_from_elsewhere(
        cx: &mut TestAppContext,
    ) {
        let fake = FakeSettings::new([("k", json!("O"))]);
        let rig = rig_on(&fake, BlockingPool::Failing, cx);
        lose_drain(&rig, "k", json!("A"), cx);
        fake.set_silently("k", json!("B"));

        rig.model.update(cx, |model, cx| {
            model.set_raw("m", json!(1), cx);
            model.flush(cx);
            model.flush_blocking().expect("saves");
        });

        assert_eq!(fake.stored("k"), Some(json!("B")));
        assert_eq!(fake.stored("m"), Some(json!(1)));
    }
}
