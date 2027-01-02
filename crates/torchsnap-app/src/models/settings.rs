// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SettingsModel`: the mirror of all settings entries over
//! `SettingsPort`, and the app's only settings writer.
//!
//! A `set` shows at once: the mirror changes, `SettingChanged` goes out
//! and observers re-render in the same frame. The store gets the value
//! later through one ordered writer:
//!
//! - The queue keeps the latest value per key, so rapid changes to one
//!   key (a slider drag) reach the store and the gadget once, with the
//!   final value.
//! - A drain starts after 150 ms without a new `set`, and at once when
//!   any window closes. Quit writes on the main thread through
//!   `flush_blocking`. At most one drain runs; it writes all queued keys
//!   with one save.
//! - Each drain and the quit write carry a `WriteTag`, and the model
//!   remembers per key the tags whose announcement has not arrived. The
//!   store announces every written key under the tag of the write, with
//!   the value it holds then, and those announcements come back through
//!   the pump. An announcement under a remembered tag is our echo: it and
//!   every older remembered tag of the key are forgotten. The echo of a
//!   write that a newer write of ours has replaced is dropped. The echo of
//!   the newest write is applied like any change, since it carries the
//!   store's current value and the mirror must end there even when
//!   another writer stored a different value in between. An announcement
//!   under no remembered tag is a change from elsewhere, whatever its
//!   value.
//! - A failed save stays visible as state (`save_failure`) until a write
//!   of this model succeeds, so a window opened later still shows it. The
//!   store keeps the values in memory and every save writes the whole file,
//!   so the next successful save carries the failed values too. A save is
//!   tried again by the next change, by `retry_save` and at quit. A window
//!   announces the failure when it appears, after each failed Retry, and
//!   after a save that fails again at most once per `REALERT_DELAY`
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
//!   and forgets all remembered tags.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, EventEmitter, Subscription, Task};
use serde_json::Value;
use torchsnap_base::settings::keys::{self, SettingKey};
use torchsnap_base::settings::{SettingChange, WriteTag};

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
    /// that failed again when [`REALERT_DELAY`] has passed since the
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
pub const REALERT_DELAY: Duration = Duration::from_secs(30);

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
    /// Per key: the tags of our writes whose echo has not arrived, oldest
    /// first.
    pending: HashMap<String, VecDeque<WriteTag>>,
    pool: BlockingPool,
    quiet_timer: Option<Task<()>>,
    drain: Option<Task<()>>,
    /// What the running drain writes. Quit writes it again itself unless
    /// the drain's job has written it already: a job that may not have
    /// started leaves it to quit.
    in_flight: Vec<Sent>,
    /// The tag the running drain writes under.
    in_flight_tag: Option<WriteTag>,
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
    /// Retry failed or it was announced again. [`REALERT_DELAY`] counts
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
            in_flight_tag: None,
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
                        setting:% = wrong.key, found:% = wrong.found; "Used the default of the setting {}: it holds {}, which is not of its type",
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
        let in_flight_tag = self.in_flight_tag.take();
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
                self.forget_awaited(in_flight_tag, &in_flight);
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
                self.forget_awaited(in_flight_tag, &in_flight);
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
        let tag = WriteTag::mint();
        self.await_echoes(tag, batch.iter().map(|(key, _)| key));
        state.order += 1;
        let result = self.port.write(batch, tag);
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
        let (batch, tag) = self.take_queue();
        if batch.is_empty() && !save_anyway {
            return;
        }
        let port = self.port.clone();
        let sent = batch.clone();
        self.in_flight = batch.clone();
        self.in_flight_tag = Some(tag);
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
            let result = port.write(batch, tag);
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
                this.update(cx, |this, cx| this.drain_finished(sent, tag, result, cx)),
            );
        }));
    }

    /// Hands the unsent values and the queue to a drain under a new tag:
    /// each key now waits for the announcements of that tag. A queued
    /// value replaces an unsent one of the same key and takes the store's current value as its baseline. An
    /// unsent value is handed out again with the baseline of the drain that
    /// lost it, unless the store changed since: then someone else wrote it,
    /// and the value is dropped.
    fn take_queue(&mut self) -> (Vec<Sent>, WriteTag) {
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
        let tag = WriteTag::mint();
        self.await_echoes(tag, batch.iter().map(|sent| &sent.key));
        (batch, tag)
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

    /// Remembers that the announcements of the write `tag` are still to
    /// come for each of `keys`.
    fn await_echoes<'a>(&mut self, tag: WriteTag, keys: impl IntoIterator<Item = &'a String>) {
        for key in keys {
            self.pending.entry(key.clone()).or_default().push_back(tag);
        }
    }

    /// Stops awaiting the announcements of the write `tag` for the keys of
    /// `batch`. The announcements of other writes of the same keys stay
    /// awaited.
    fn forget_awaited(&mut self, tag: Option<WriteTag>, batch: &[Sent]) {
        let Some(tag) = tag else { return };
        for sent in batch {
            let Some(awaited) = self.pending.get_mut(&sent.key) else {
                continue;
            };
            awaited.retain(|awaiting| *awaiting != tag);
            if awaited.is_empty() {
                self.pending.remove(&sent.key);
            }
        }
    }

    fn drain_finished(
        &mut self,
        batch: Vec<Sent>,
        tag: WriteTag,
        result: Result<Result<(), PortError>, crate::bridge::main_thread::BridgeError>,
        cx: &mut Context<Self>,
    ) {
        let keys: Vec<String> = batch.iter().map(|sent| sent.key.clone()).collect();
        self.drain = None;
        self.in_flight.clear();
        self.in_flight_tag = None;
        let mut lost = false;
        let failure = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(error) => {
                // The job may never have reached the store's announcements.
                self.forget_awaited(Some(tag), &batch);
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
                .is_none_or(|last| now.saturating_duration_since(last) >= REALERT_DELAY)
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
                log::error!(reason:% = error; "Could not save the settings: {error}");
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
                log::warn!(missed = missed; "Reloaded all settings after missing {missed} changes");
                self.reload(cx);
            }
        }
    }

    fn apply_change(&mut self, change: SettingChange, cx: &mut Context<Self>) {
        let mut echo = false;
        if let Some(tag) = change.writer
            && let Some(awaited) = self.pending.get_mut(&change.key)
            && let Some(position) = awaited.iter().position(|awaiting| *awaiting == tag)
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
    ///
    /// The values of a drain whose job has not written yet are dropped the
    /// same way: they show reverted until the job's announcement brings
    /// them back. Keeping them would leave the mirror on our value for good
    /// when the store holds a newer value of someone else, since a lag may
    /// have swallowed that announcement. A short revert that ends right
    /// beats a mirror that can stay wrong. The tests
    /// `a_lag_clears_what_the_running_drain_awaits` (the job wrote first)
    /// and `a_lag_before_the_drains_job_wrote_reverts_the_value_until_the_echo`
    /// pin the two orders.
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
#[path = "settings_tests.rs"]
mod tests;
