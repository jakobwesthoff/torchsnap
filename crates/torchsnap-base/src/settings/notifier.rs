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
// and WebsiteMetadataService. They watch host keys only, so
// each channel knows the type and the default of its key from
// the table in `keys`.
// =========================================================

use std::collections::HashMap;
use std::sync::Mutex;

use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::watch;

use super::keys::{self, SettingKey};

// =========================================================
// SettingsWatch — typed receiver wrapper
// =========================================================

/// A typed wrapper around `watch::Receiver<Value>` that
/// deserializes the channel's `serde_json::Value` into `T` on
/// each read.
///
/// Consumers never deal with raw JSON — they get `T` directly.
pub struct SettingsWatch<T> {
    rx: watch::Receiver<Value>,
    _marker: std::marker::PhantomData<T>,
}

impl<T: DeserializeOwned> SettingsWatch<T> {
    /// Read the current value. It is the key's default while the key is
    /// missing or holds a value of another type.
    pub fn get(&self) -> T {
        let value = self.rx.borrow();
        serde_json::from_value(value.clone())
            .expect("a channel holds only values of its key's type")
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
    /// that are not running on the Tokio runtime.
    ///
    /// Returns `None` if the sender was dropped (notifier shut down).
    pub fn blocking_changed(&mut self) -> Option<T> {
        crate::runtime::block_on(self.rx.changed()).ok()?;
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
    /// Map from full key to its channel.
    channels: Mutex<HashMap<&'static str, Channel>>,
}

struct Channel {
    /// Holds the latest value of the key, as [`usable`] returns it.
    tx: watch::Sender<Value>,
    /// [`usable`] for the key's type.
    usable: fn(Value) -> Value,
}

/// What the channel of `K` holds for `value`: the default of `K` for a
/// missing key (`null`) and for a value of another type (ADR 3). The latter
/// is logged here, so one bad value gives one warning however many
/// subscribers read it.
fn usable<K: SettingKey>(value: Value) -> Value {
    let read = keys::read::<K>(Some(&value)).unwrap_or_else(|(default, wrong)| {
        log::warn!(
            setting:% = wrong.key, found:% = wrong.found;
            "Used the default of the setting {}: it holds {}, which is not of its type",
            wrong.key,
            wrong.found
        );
        default
    });
    keys::to_stored::<K>(&read)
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

    /// Subscribe to changes of the key `K`, seeding the
    /// channel with the given initial value as the store holds it,
    /// `null` for none.
    ///
    /// If a channel for this key already exists, the initial
    /// value is ignored and a new receiver is returned on the
    /// existing channel.
    pub fn watch_with_initial<K: SettingKey>(&self, initial: Value) -> SettingsWatch<K::Value> {
        let mut channels = self.channels.lock().expect("channels not poisoned");

        let rx = if let Some(channel) = channels.get(K::KEY) {
            channel.tx.subscribe()
        } else {
            let (tx, rx) = watch::channel(usable::<K>(initial));
            let channel = Channel {
                tx,
                usable: usable::<K>,
            };
            channels.insert(K::KEY, channel);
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

        if let Some(channel) = channels.get(key) {
            // send() only fails if all receivers are dropped,
            // which is fine — the channel will be recreated if
            // someone watches again.
            crate::best_effort::discard(
                channel.tx.send((channel.usable)(value)),
                "the receiver may be gone",
            );
        }
    }
}

// =========================================================
// Tests
// =========================================================

#[cfg(test)]
#[path = "notifier_tests.rs"]
mod tests;
