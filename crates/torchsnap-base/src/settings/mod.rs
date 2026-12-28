// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

pub mod coalescing_dispatcher;
pub mod console_start;
mod gadget_keys;
pub mod keys;
#[cfg(any(test, feature = "test-support"))]
pub mod memory;
mod migrations;
pub mod notifier;
pub mod store;

pub use gadget_keys::{
    GadgetKey, enabled_key, gadget_key_prefix, gadget_setting_key, is_key_of, parse_gadget_key,
};
pub use store::{
    Durability, FileSettingsStore, Recovered, SettingChange, SettingsStore, SettingsStoreError,
    WriteTag,
};

// A gadget's settings page is part of its manifest, so its model and
// its checks live with the manifest rules (`torchsnap-gadget-manifest`).
pub use torchsnap_gadget_manifest::{page, page_error};

// =========================================================
// Settings Infrastructure
//
// Two types serve different phases of the settings lifecycle:
//
// - SettingsInit: used once at startup to ensure default values
//   exist in the store. Works for both global app settings and
//   per-gadget settings via a key prefix.
//
// - GadgetSettings: runtime read wrapper injected into gadgets
//   during setup. Scopes all reads to `gadgets.<id>.` so gadgets
//   can only access their own namespace.
// =========================================================

use std::collections::HashMap;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::Value;
use torchsnap_gadget_manifest::GadgetId;

// =========================================================
// SettingsInit
// =========================================================

/// Builder for ensuring default setting values exist in the store.
///
/// Load current values with `from_store`, chain `ensure()` calls to
/// fill in any missing keys, then `apply()` to write back. Keys that
/// already have a value are left untouched.
///
/// ```ignore
/// SettingsInit::from_store(&store, "gadgets.app-torchsnap-clipboard-manager.")
///     .ensure("polling_interval", 500)
///     .ensure("retention_days", 30)
///     .apply(&store, "gadgets.app-torchsnap-clipboard-manager.");
/// ```
pub struct SettingsInit {
    entries: HashMap<String, Value>,
}

impl SettingsInit {
    /// An initializer that holds no key yet.
    pub fn empty() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }

    /// The keys this initializer holds, by their short names.
    pub fn entries(&self) -> &HashMap<String, Value> {
        &self.entries
    }

    /// Load all keys matching `prefix` from the store.
    ///
    /// The prefix is stripped from keys in the returned map, so
    /// callers work with short names (e.g., `"polling_interval"`
    /// rather than `"gadgets.app-torchsnap-clipboard-manager.polling_interval"`).
    pub fn from_store(store: &Arc<dyn SettingsStore>, prefix: &str) -> Self {
        let mut entries = HashMap::new();
        for (key, value) in store.entries() {
            if let Some(short_key) = key.strip_prefix(prefix) {
                entries.insert(short_key.to_string(), value);
            }
        }
        Self { entries }
    }

    /// Set `key` to `default` only if it does not already exist.
    ///
    /// This is the primary building block for declaring defaults.
    /// Chain multiple calls to fill in all expected keys:
    ///
    /// ```ignore
    /// settings
    ///     .ensure("retention_days", 30)
    ///     .ensure("track_images", true)
    /// ```
    #[must_use]
    pub fn ensure(mut self, key: &str, default: impl Into<Value>) -> Self {
        self.entries
            .entry(key.to_string())
            .or_insert_with(|| default.into());
        self
    }

    /// Remove a key from the initializer, returning its value if present.
    ///
    /// The documented primitive for settings-key migrations: pull the
    /// value out under its old name, then re-insert it via `ensure`
    /// under the new name.
    ///
    /// ```ignore
    /// if let Some(old) = settings.remove("poll_interval") {
    ///     settings = settings.ensure("polling_interval", old);
    /// }
    /// ```
    #[allow(dead_code)]
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        self.entries.remove(key)
    }

    /// Write all entries back to the store under the given prefix.
    ///
    /// Each key in the map is prefixed before writing, so
    /// `"retention_days"` becomes `"{prefix}retention_days"` in the
    /// store. The store is saved to disk after all writes.
    pub fn apply(self, store: &Arc<dyn SettingsStore>, prefix: &str) {
        for (key, value) in self.entries {
            let full_key = format!("{prefix}{key}");
            // Only write keys that don't already exist or whose value
            // changed. Since `from_store` loaded the current state and
            // `ensure` only fills gaps, most keys will already match —
            // but migrations via `remove` + `ensure` can produce new
            // values that need writing.
            store.set(&full_key, value);
        }
        // Persist to disk so the defaults are in the file at once. A
        // failed save leaves them in memory only, which is enough to
        // run on, so it is a warning.
        if let Err(error) = store.save() {
            log::warn!(
                "settings: save the seeded defaults: {}",
                crate::error::Chain(&error)
            );
        }
    }
}

// =========================================================
// GadgetSettings
// =========================================================

/// Scoped read-only access to a gadget's settings namespace.
///
/// Wraps the app-wide settings store with a fixed key prefix
/// (`gadgets.<id>.`) so gadgets can read their own settings
/// without knowing the full key path.
///
/// Injected into `Gadget::enable()` (via `GadgetContext`)
/// after defaults have been initialized via `SettingsInit`.
pub struct GadgetSettings {
    store: Arc<dyn SettingsStore>,
    prefix: String,
}

impl Clone for GadgetSettings {
    fn clone(&self) -> Self {
        Self {
            store: Arc::clone(&self.store),
            prefix: self.prefix.clone(),
        }
    }
}

impl GadgetSettings {
    /// Create a new scoped settings reader for the given gadget ID.
    pub fn new(store: Arc<dyn SettingsStore>, gadget_id: &GadgetId) -> Self {
        Self {
            store,
            prefix: gadget_key_prefix(gadget_id),
        }
    }

    /// Read a setting value, deserializing from the stored JSON.
    ///
    /// Returns `None` if the key does not exist. Panics should not
    /// occur if defaults were initialized correctly via `SettingsInit`.
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let full_key = format!("{}{}", self.prefix, key);
        self.store
            .get(&full_key)
            .and_then(|v| serde_json::from_value(v).ok())
    }

    /// Read the raw JSON-encoded value for `key` as a string.
    ///
    /// Returns `None` if the key does not exist. Used by the WASM
    /// gadget bridge — WIT has no opaque JSON value type, so the
    /// host hands the JSON across the boundary as a string and the
    /// guest parses it on its side.
    ///
    /// Equivalent to `serde_json::to_string(&self.store.get(key))`,
    /// but skips the round-trip through `serde_json::Value` if the
    /// key is missing.
    pub fn get_raw(&self, key: &str) -> Option<String> {
        let full_key = format!("{}{}", self.prefix, key);
        self.store
            .get(&full_key)
            .and_then(|v| serde_json::to_string(&v).ok())
    }
}

#[cfg(test)]
mod tests;
