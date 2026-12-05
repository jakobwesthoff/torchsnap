// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `FakeSettings`: a `SettingsPort` over an in-memory store that behaves
//! like core's `FileSettingsStore` (an announcement carries the value the
//! store holds when it goes out) and records every write.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::stream::BoxStream;
use serde_json::Value;
use torchsnap_core::error::SharedError;
use torchsnap_core::settings::{SettingChange, WriteTag};

use gpui::{App, AppContext as _, Entity};

use crate::bridge::call::BlockingPool;
use crate::bridge::pump::Broadcast;
use crate::models::settings::SettingsModel;
use crate::ports::PortError;
use crate::ports::settings::SettingsPort;

type Hook = Box<dyn FnOnce(&FakeSettings) + Send>;

#[derive(Default)]
struct State {
    entries: BTreeMap<String, Value>,
    /// Each `write` call's changes, in order.
    writes: Vec<Vec<(String, Value)>>,
    failing_saves: bool,
    /// The failing save reports no cause.
    failing_without_cause: bool,
    after_next_write: Option<Hook>,
    before_next_write: Option<Hook>,
    between_set_and_announce: Option<Hook>,
    /// The next write is stored but not announced, as an announcement
    /// lost to a lagging subscriber would be.
    mute_next_write: bool,
    subscribers: Vec<mpsc::UnboundedSender<Broadcast<SettingChange>>>,
}

#[derive(Default)]
pub struct FakeSettings {
    state: Mutex<State>,
}

impl FakeSettings {
    pub fn new(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Arc<Self> {
        let fake = Self::default();
        fake.lock().entries = entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        Arc::new(fake)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A test that panicked while holding the lock has failed already.
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn announce(&self, item: Broadcast<SettingChange>) {
        let subscribers = self.lock().subscribers.clone();
        for subscriber in subscribers {
            torchsnap_core::best_effort::discard(
                subscriber.unbounded_send(item.clone()),
                "the receiver may be gone",
            );
        }
    }

    /// What the store holds for `key`.
    pub fn stored(&self, key: &str) -> Option<Value> {
        self.lock().entries.get(key).cloned()
    }

    /// Every `write` so far.
    pub fn writes(&self) -> Vec<Vec<(String, Value)>> {
        self.lock().writes.clone()
    }

    /// Makes every following save fail.
    pub fn fail_saves(&self) {
        self.lock().failing_saves = true;
    }

    /// Makes every following save fail with a message and no cause.
    pub fn fail_saves_without_cause(&self) {
        let mut state = self.lock();
        state.failing_saves = true;
        state.failing_without_cause = true;
    }

    /// Makes the following saves succeed again.
    pub fn heal_saves(&self) {
        let mut state = self.lock();
        state.failing_saves = false;
        state.failing_without_cause = false;
    }

    /// Runs `hook` right after the next write announced its keys, for a
    /// change from elsewhere that lands while a write is in flight.
    pub fn after_next_write(&self, hook: impl FnOnce(&FakeSettings) + Send + 'static) {
        self.lock().after_next_write = Some(Box::new(hook));
    }

    /// Runs `hook` at the start of the next write, before it changes the
    /// store, for a change from elsewhere that lands before our write does.
    pub fn before_next_write(&self, hook: impl FnOnce(&FakeSettings) + Send + 'static) {
        self.lock().before_next_write = Some(Box::new(hook));
    }

    /// Runs `hook` in the next write after it changed the store and before
    /// it announces, for a change from elsewhere that lands in between, so
    /// the write's announcements carry the other writer's value.
    pub fn between_set_and_announce_of_next_write(
        &self,
        hook: impl FnOnce(&FakeSettings) + Send + 'static,
    ) {
        self.lock().between_set_and_announce = Some(Box::new(hook));
    }

    /// Stores the next write without announcing it.
    pub fn swallow_next_announcements(&self) {
        self.lock().mute_next_write = true;
    }

    /// A change made by someone other than the settings model: the gadget
    /// host, a reload of the file.
    pub fn foreign_change(&self, key: &str, value: Value) {
        self.lock().entries.insert(key.to_owned(), value.clone());
        self.announce(Broadcast::Item(SettingChange {
            key: key.to_owned(),
            value,
            writer: None,
        }));
    }

    /// The announcement of the write `tag` names for `key`, carrying
    /// `value` as the store's value, as a write of the port sends it.
    pub fn echo_of(&self, tag: WriteTag, key: &str, value: Value) {
        self.lock().entries.insert(key.to_owned(), value.clone());
        self.announce(Broadcast::Item(SettingChange {
            key: key.to_owned(),
            value,
            writer: Some(tag),
        }));
    }

    /// Tells the subscribers they missed `missed` announcements.
    pub fn lag(&self, missed: u64) {
        self.announce(Broadcast::Lagged(missed));
    }

    /// How many subscribers still listen.
    pub fn listening(&self) -> usize {
        self.lock()
            .subscribers
            .iter()
            .filter(|subscriber| !subscriber.is_closed())
            .count()
    }

    /// Removes `key` from the store without announcing it.
    pub fn remove_silently(&self, key: &str) {
        self.lock().entries.remove(key);
    }

    /// Changes the store without announcing it, as a missed announcement
    /// would leave it.
    pub fn set_silently(&self, key: &str, value: Value) {
        self.lock().entries.insert(key.to_owned(), value);
    }
}

impl SettingsPort for FakeSettings {
    fn entries(&self) -> Vec<(String, Value)> {
        self.lock()
            .entries
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    fn write(&self, changes: Vec<(String, Value)>, tag: WriteTag) -> Result<(), PortError> {
        let before = self.lock().before_next_write.take();
        if let Some(hook) = before {
            hook(self);
        }
        {
            let mut state = self.lock();
            for (key, value) in &changes {
                if value.is_null() {
                    state.entries.remove(key);
                } else {
                    state.entries.insert(key.clone(), value.clone());
                }
            }
        }
        let between = self.lock().between_set_and_announce.take();
        if let Some(hook) = between {
            hook(self);
        }
        let (announcements, result, hook) = {
            let mut state = self.lock();
            let result = if state.failing_saves && state.failing_without_cause {
                Err(PortError::new("Could not save the settings"))
            } else if state.failing_saves {
                Err(PortError::caused_by(
                    "Could not save the settings",
                    SharedError::msg("disk full"),
                ))
            } else {
                Ok(())
            };
            let announcements: Vec<_> = changes
                .iter()
                .map(|(key, _)| SettingChange {
                    key: key.clone(),
                    value: state.entries.get(key).cloned().unwrap_or(Value::Null),
                    writer: Some(tag),
                })
                .collect();
            state.writes.push(changes);
            let announcements = if std::mem::take(&mut state.mute_next_write) {
                Vec::new()
            } else {
                announcements
            };
            (announcements, result, state.after_next_write.take())
        };
        for announcement in announcements {
            self.announce(Broadcast::Item(announcement));
        }
        if let Some(hook) = hook {
            hook(self);
        }
        result
    }

    fn changes(&self) -> BoxStream<'static, Broadcast<SettingChange>> {
        let (sender, receiver) = mpsc::unbounded();
        self.lock().subscribers.push(sender);
        receiver.boxed()
    }
}

/// A settings model over `fake`, its writes on GPUI's test executor, for
/// tests of views that read settings.
pub fn settings_model(fake: Arc<FakeSettings>, cx: &mut App) -> Entity<SettingsModel> {
    settings_model_on(fake, BlockingPool::TEST_EXECUTOR, cx)
}

/// [`settings_model`] or [`settings_model_held`], for a test helper that
/// builds its app either way.
pub type MakeSettings = fn(Arc<FakeSettings>, &mut App) -> Entity<SettingsModel>;

/// A settings model over `fake` whose writes wait until
/// [`run_held_writes`] runs them, for a view test that looks at the view
/// while a write runs.
pub fn settings_model_held(fake: Arc<FakeSettings>, cx: &mut App) -> Entity<SettingsModel> {
    settings_model_on(fake, BlockingPool::DEFERRED, cx)
}

/// Runs the writes that models of [`settings_model_held`] hold. The
/// caller then lets the executor run, so the models see the results.
pub fn run_held_writes() {
    crate::test_support::pools::run_deferred_jobs();
}

fn settings_model_on(
    fake: Arc<FakeSettings>,
    pool: BlockingPool,
    cx: &mut App,
) -> Entity<SettingsModel> {
    // Every test that opens a window builds a settings model first, and
    // the app's start installs a surface before any window opens, so the
    // helper installs GPUI's where the test has not put a recorder.
    if !cx.has_global::<crate::shell::surface::Surface>() {
        cx.set_global(crate::shell::surface::Surface::gpui());
    }
    let port: Arc<dyn SettingsPort> = fake;
    cx.new(|cx| SettingsModel::with_pool(port, pool, cx))
}
