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
//!   tried again by the next change, by `retry_save` and at quit.
//! - A lag of the subscription (`Broadcast::Lagged`) reloads every entry
//!   and forgets all remembered values: a lost echo must not make a later
//!   change from elsewhere look like ours.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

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
    /// Why the last write failed, until a write of this model succeeds.
    /// A save by another component (the update machine, a gadget install)
    /// that succeeds meanwhile writes the same values but is not seen
    /// here.
    save_failure: Option<PortError>,
    /// A Retry arrived while a drain was running; it gets one more
    /// attempt when that drain ends in a failure.
    retry_requested: bool,
    /// The values of a drain whose job was lost (cancelled or panicked),
    /// so it is unknown whether the store got them or announced them.
    /// They are sent again with the next write. Kept apart from `queue`:
    /// a queued key ignores changes from elsewhere, and these must not.
    unsent: Vec<(String, Value)>,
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
            save_failure: None,
            retry_requested: false,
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

    /// Writes the queue on the calling thread and returns when it is on
    /// disk. Only for quit, where nothing may wait for a later frame. The
    /// write also happens with an empty queue while a save has failed or
    /// a drain is running: the port never overlaps writes, so it waits
    /// for that drain, and saves the whole store again if the drain
    /// failed.
    pub fn flush_blocking(&mut self) -> Result<(), PortError> {
        self.quiet_timer = None;
        let batch = self.take_queue();
        if batch.is_empty() && self.save_failure.is_none() && self.drain.is_none() {
            return Ok(());
        }
        let result = self.port.write(batch);
        self.save_failure = result.as_ref().err().cloned();
        result
    }

    /// Why the last write failed, while no later write of this model has
    /// succeeded.
    pub fn save_failure(&self) -> Option<&PortError> {
        self.save_failure.as_ref()
    }

    /// Writes again after a failed save: one drain, even with an empty
    /// queue, since the store holds the failed values and a save writes
    /// them all. Does nothing without a failure.
    pub fn retry_save(&mut self, cx: &mut Context<Self>) {
        if self.save_failure.is_none() {
            return;
        }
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
        let keys: Vec<String> = batch.iter().map(|(key, _)| key.clone()).collect();
        let job = self.pool.run(cx, move || port.write(batch));
        self.drain = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            torchsnap_ui::released::ignore_released(
                this.update(cx, |this, cx| this.drain_finished(keys, result, cx)),
            );
        }));
    }

    /// Hands the unsent values and the queue to a drain: each value now
    /// waits for its echo. A queued value replaces an unsent one of the
    /// same key.
    fn take_queue(&mut self) -> Vec<(String, Value)> {
        let mut batch = std::mem::take(&mut self.unsent);
        for (key, value) in std::mem::take(&mut self.queue) {
            match batch.iter_mut().find(|(unsent, _)| *unsent == key) {
                Some((_, slot)) => *slot = value,
                None => batch.push((key, value)),
            }
        }
        for (key, value) in &batch {
            self.pending
                .entry(key.clone())
                .or_default()
                .push_back(value.clone());
        }
        batch
    }

    fn drain_finished(
        &mut self,
        keys: Vec<String>,
        result: Result<Result<(), PortError>, crate::bridge::main_thread::BridgeError>,
        cx: &mut Context<Self>,
    ) {
        self.drain = None;
        let mut lost = false;
        let failure = match result {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(error),
            Err(error) => {
                // The job may never have reached the store's announcements.
                for key in &keys {
                    self.pending.remove(key);
                }
                lost = true;
                Some(PortError::caused_by("Could not save the settings", error))
            }
        };
        let retry = std::mem::take(&mut self.retry_requested);
        let restart = !self.queue.is_empty() || (retry && failure.is_some());
        match failure {
            Some(error) => {
                log::error!("saving the settings failed: {error}");
                if lost {
                    self.keep_unsent(&keys);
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

    /// Remembers the current value of each key of a lost drain, for the
    /// next write. A removed key is sent as `null`.
    fn keep_unsent(&mut self, keys: &[String]) {
        for key in keys {
            if self.unsent.iter().any(|(unsent, _)| unsent == key) {
                continue;
            }
            let value = self.entries.get(key).cloned().unwrap_or(Value::Null);
            self.unsent.push((key.clone(), value));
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
            self.unsent.retain(|(unsent, _)| *unsent != change.key);
        }
        // A queued value of ours goes to the store after this change, so
        // it wins there; the mirror already shows it.
        if self.queue.iter().any(|(queued, _)| *queued == change.key) {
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
    /// reverted.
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
            let keys = batch.into_iter().map(|(key, _)| key).collect();
            model.drain_finished(
                keys,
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
    fn flush_blocking_waits_for_a_drain_that_has_not_run_yet(cx: &mut TestAppContext) {
        let fake = FakeSettings::new([]);
        let rig = rig(&fake, cx);
        rig.model.update(cx, |model, cx| {
            model.set_raw("a", json!(1), cx);
            model.flush(cx);
            // The drain is spawned, the queue is empty, nothing written.
            assert!(fake.writes().is_empty());
            model.flush_blocking().expect("saves");
        });
        assert!(
            !fake.writes().is_empty(),
            "the quit write goes through the port, which makes it wait for the drain"
        );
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
            let keys = batch.into_iter().map(|(key, _)| key).collect();
            model.drain_finished(
                keys,
                Err(crate::bridge::main_thread::BridgeError::TaskFailed),
                cx,
            );
        });
        cx.run_until_parked();

        let failed = rig.failed();
        assert_eq!(failed.len(), 2);
        assert_eq!(failed[1].keys, ["a", "b"]);
    }
}
