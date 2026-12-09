// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A settings store in memory, for tests of this crate and, behind the
//! `test-support` feature, of the crates above it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::settings::store::{SettingChange, SettingsStore, SettingsStoreError, WriteTag};

/// Settings store that keeps its keys in memory, counts saves, and
/// can be told to fail on save.
pub struct MemorySettings {
    entries: Mutex<BTreeMap<String, Value>>,
    saves: AtomicUsize,
    fail_save: bool,
    notified: Mutex<Vec<(String, Option<WriteTag>)>>,
    changes: broadcast::Sender<SettingChange>,
}

impl MemorySettings {
    pub fn with_keys(keys: &[&str]) -> Self {
        Self {
            entries: Mutex::new(keys.iter().map(|k| (k.to_string(), json!(true))).collect()),
            saves: AtomicUsize::new(0),
            fail_save: false,
            notified: Mutex::new(Vec::new()),
            changes: broadcast::channel(4).0,
        }
    }

    #[must_use]
    pub fn failing_save(mut self) -> Self {
        self.fail_save = true;
        self
    }

    pub fn save_count(&self) -> usize {
        self.saves.load(Ordering::SeqCst)
    }

    /// The keys announced with `notify` or `notify_as`, in order.
    pub fn notified(&self) -> Vec<String> {
        self.notified_by_writer()
            .into_iter()
            .map(|(key, _)| key)
            .collect()
    }

    /// The keys announced, each with the writer it was tagged with.
    pub fn notified_by_writer(&self) -> Vec<(String, Option<WriteTag>)> {
        self.notified
            .lock()
            .expect("test settings lock is never poisoned")
            .clone()
    }
}

impl SettingsStore for MemorySettings {
    fn get(&self, key: &str) -> Option<Value> {
        self.entries
            .lock()
            .expect("test settings lock is never poisoned")
            .get(key)
            .cloned()
    }

    fn set(&self, key: &str, value: Value) {
        self.entries
            .lock()
            .expect("test settings lock is never poisoned")
            .insert(key.to_string(), value);
    }

    fn delete(&self, key: &str) -> bool {
        self.entries
            .lock()
            .expect("test settings lock is never poisoned")
            .remove(key)
            .is_some()
    }

    fn keys(&self) -> Vec<String> {
        self.entries
            .lock()
            .expect("test settings lock is never poisoned")
            .keys()
            .cloned()
            .collect()
    }

    fn entries(&self) -> Vec<(String, Value)> {
        self.entries
            .lock()
            .expect("test settings lock is never poisoned")
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    fn save(&self) -> Result<(), SettingsStoreError> {
        self.saves.fetch_add(1, Ordering::SeqCst);
        if self.fail_save {
            return Err(SettingsStoreError::Save {
                path: PathBuf::from("settings.json"),
                source: "disk full".into(),
            });
        }
        Ok(())
    }

    fn announce(&self, key: &str, writer: Option<WriteTag>) {
        self.notified
            .lock()
            .expect("test settings lock is never poisoned")
            .push((key.to_string(), writer));
    }

    fn subscribe(&self) -> broadcast::Receiver<SettingChange> {
        self.changes.subscribe()
    }
}
