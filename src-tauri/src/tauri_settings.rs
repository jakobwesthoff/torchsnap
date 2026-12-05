// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings store backed by the Tauri store plugin
//
// The launcher frontend writes `settings.json` through the plugin and
// announces each write with the `settings-changed` event. The event
// listener in `lib.rs` calls `notify` for it, which fans the change out
// to the core's subscribers.
// =========================================================

use std::sync::Arc;

use anyhow::Context;
use serde_json::Value;
use tauri::Wry;
use tauri_plugin_store::Store;
use tokio::sync::broadcast;

use crate::settings::{SettingChange, SettingsStore};

const CHANGE_CAPACITY: usize = 256;

pub struct TauriSettingsStore {
    store: Arc<Store<Wry>>,
    changes: broadcast::Sender<SettingChange>,
}

impl TauriSettingsStore {
    pub fn new(store: Arc<Store<Wry>>) -> Self {
        let (changes, _) = broadcast::channel(CHANGE_CAPACITY);
        Self { store, changes }
    }
}

impl SettingsStore for TauriSettingsStore {
    fn get(&self, key: &str) -> Option<Value> {
        self.store.get(key)
    }

    fn set(&self, key: &str, value: Value) {
        self.store.set(key, value);
    }

    fn delete(&self, key: &str) -> bool {
        self.store.delete(key)
    }

    fn keys(&self) -> Vec<String> {
        self.store.keys()
    }

    fn entries(&self) -> Vec<(String, Value)> {
        self.store.entries()
    }

    fn save(&self) -> anyhow::Result<()> {
        self.store
            .save()
            .context("write the settings store to disk")
    }

    fn notify(&self, key: &str) {
        let value = self.store.get(key).unwrap_or(Value::Null);
        let _ = self.changes.send(SettingChange {
            key: key.to_string(),
            value,
        });
    }

    fn subscribe(&self) -> broadcast::Receiver<SettingChange> {
        self.changes.subscribe()
    }
}
