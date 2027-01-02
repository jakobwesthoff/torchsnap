// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use super::SettingsStore;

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

    /// Write all entries back to the store under the given prefix.
    ///
    /// Each key in the map is prefixed before writing, so
    /// `"retention_days"` becomes `"{prefix}retention_days"` in the
    /// store. The store is saved to disk after all writes.
    pub fn apply(self, store: &Arc<dyn SettingsStore>, prefix: &str) {
        for (key, value) in self.entries {
            let full_key = format!("{prefix}{key}");
            store.set(&full_key, value);
        }
        // Persist to disk so the defaults are in the file at once. A
        // failed save leaves them in memory only, which is enough to
        // run on, so it is a warning.
        if let Err(error) = store.save() {
            log::warn!(
                reason:% = crate::error::Chain(&error);
                "Could not save the default settings: {}",
                crate::error::Chain(&error)
            );
        }
    }
}
