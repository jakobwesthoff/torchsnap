// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings Notifier
//
// Reactive settings change propagation. When a setting changes
// in the store, the caller reads the new value and calls
// `notify(key, value)` on the notifier. Subscribers
// receive the update through `tokio::sync::watch` channels.
//
// `SettingsNotifier` is the app-wide layer that manages watch
// channels per full key (e.g., `frecency.enabled`). Used by
// non-gadget subsystems like FrecencyStore, control socket,
// and WebsiteMetadataService.
// =========================================================

use std::collections::HashMap;
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::watch;

// =========================================================
// SettingsWatch — typed receiver wrapper
// =========================================================

/// A typed wrapper around `watch::Receiver<Value>` that
/// deserializes the stored `serde_json::Value` into `T` on
/// each read.
///
/// Consumers never deal with raw JSON — they get `T` directly.
pub struct SettingsWatch<T> {
    rx: watch::Receiver<Value>,
    _marker: std::marker::PhantomData<T>,
}

impl<T: DeserializeOwned> SettingsWatch<T> {
    /// Read the current value, deserializing from the stored JSON.
    ///
    /// # Panics
    ///
    /// Panics if the stored value cannot be deserialized into `T`.
    /// This should not happen if defaults were initialized correctly
    /// via `SettingsInit`.
    pub fn get(&self) -> T {
        let value = self.rx.borrow();
        serde_json::from_value(value.clone()).expect("settings watch value deserializes to T")
    }

    /// Wait for the value to change, then return the new value.
    ///
    /// Returns `None` if the sender was dropped (notifier shut down).
    pub async fn changed(&mut self) -> Option<T> {
        self.rx.changed().await.ok()?;
        Some(self.get())
    }

    /// Block the current thread until the value changes, then return
    /// the new value. Intended for use in dedicated background threads
    /// (e.g., the retention cleanup thread) that are not running on
    /// the Tokio runtime.
    ///
    /// Returns `None` if the sender was dropped (notifier shut down).
    pub fn blocking_changed(&mut self) -> Option<T> {
        torchsnap_base::runtime::block_on(self.rx.changed()).ok()?;
        Some(self.get())
    }
}

impl<T> Clone for SettingsWatch<T> {
    fn clone(&self) -> Self {
        Self {
            rx: self.rx.clone(),
            _marker: std::marker::PhantomData,
        }
    }
}

// =========================================================
// SettingsNotifier — app-wide channel manager
// =========================================================

/// App-wide settings change notifier.
///
/// Manages one `watch` channel per observed key. The caller that
/// sees a setting change calls `notify()`;
/// subscribers hold `SettingsWatch<T>` receivers.
///
/// The notifier itself does not hold a reference to the
/// settings store — callers provide values when subscribing
/// (`watch_with_initial`) or notifying (`notify`). This keeps
/// the core free of a store dependency for testability.
pub struct SettingsNotifier {
    /// Map from full key to the watch sender. Each sender
    /// holds the latest `serde_json::Value` for that key.
    channels: Mutex<HashMap<String, watch::Sender<Value>>>,
}

impl Default for SettingsNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsNotifier {
    pub fn new() -> Self {
        Self {
            channels: Mutex::new(HashMap::new()),
        }
    }

    /// Subscribe to changes for a specific key, seeding the
    /// channel with the given initial value.
    ///
    /// If a channel for this key already exists, the initial
    /// value is ignored and a new receiver is returned on the
    /// existing channel.
    pub fn watch_with_initial<T: DeserializeOwned>(
        &self,
        key: &str,
        initial: Value,
    ) -> SettingsWatch<T> {
        let mut channels = self.channels.lock().expect("channels not poisoned");

        let rx = if let Some(tx) = channels.get(key) {
            tx.subscribe()
        } else {
            let (tx, rx) = watch::channel(initial);
            channels.insert(key.to_string(), tx);
            rx
        };

        SettingsWatch {
            rx,
            _marker: std::marker::PhantomData,
        }
    }

    /// Push a new value for a key to all subscribers.
    ///
    /// Keys without active subscribers are silently ignored.
    pub fn notify(&self, key: &str, value: Value) {
        let channels = self.channels.lock().expect("channels not poisoned");

        if let Some(tx) = channels.get(key) {
            // send() only fails if all receivers are dropped,
            // which is fine — the channel will be recreated if
            // someone watches again.
            torchsnap_base::best_effort::discard(tx.send(value), "the receiver may be gone");
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "notifier_tests.rs"]
mod tests;
