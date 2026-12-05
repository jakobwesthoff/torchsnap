// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

pub mod coalescing_dispatcher;
pub mod dispatch;
pub mod keys;
pub mod notifier;
pub mod store;

pub use store::{FileSettingsStore, Recovered, SettingChange, SettingsStore, SettingsStoreError};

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
/// SettingsInit::from_store(&store, "gadgets.clipboard-manager.")
///     .ensure("pollingInterval", 500)
///     .ensure("retentionDays", 30)
///     .apply(&store, "gadgets.clipboard-manager.");
/// ```
pub struct SettingsInit {
    entries: HashMap<String, Value>,
}

impl SettingsInit {
    /// Load all keys matching `prefix` from the store.
    ///
    /// The prefix is stripped from keys in the returned map, so
    /// callers work with short names (e.g., `"pollingInterval"`
    /// rather than `"gadgets.clipboard-manager.pollingInterval"`).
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
    ///     .ensure("retentionDays", 30)
    ///     .ensure("trackImages", true)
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
    /// if let Some(old) = settings.remove("pollInterval") {
    ///     settings = settings.ensure("pollingInterval", old);
    /// }
    /// ```
    #[allow(dead_code)]
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        self.entries.remove(key)
    }

    /// Write all entries back to the store under the given prefix.
    ///
    /// Each key in the map is prefixed before writing, so
    /// `"retentionDays"` becomes `"{prefix}retentionDays"` in the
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
    pub fn new(store: Arc<dyn SettingsStore>, gadget_id: &str) -> Self {
        Self {
            store,
            prefix: format!("gadgets.{gadget_id}."),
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
mod tests {
    use serde_json::json;

    use super::*;

    fn store() -> (tempfile::TempDir, Arc<dyn SettingsStore>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(dir.path().join("settings.json")).expect("opens"));
        (dir, store)
    }

    #[test]
    fn init_fills_missing_keys_and_keeps_stored_values() {
        let (_dir, store) = store();
        store.set("gadgets.clipboard-manager.retentionDays", json!(7));

        SettingsInit::from_store(&store, "gadgets.clipboard-manager.")
            .ensure("retentionDays", 30)
            .ensure("trackImages", true)
            .apply(&store, "gadgets.clipboard-manager.");

        assert_eq!(
            store.get("gadgets.clipboard-manager.retentionDays"),
            Some(json!(7))
        );
        assert_eq!(
            store.get("gadgets.clipboard-manager.trackImages"),
            Some(json!(true))
        );
    }

    #[test]
    fn init_only_sees_keys_under_its_prefix() {
        let (_dir, store) = store();
        store.set("gadgets.a.size", json!(1));
        store.set("gadgets.b.size", json!(2));

        let mut init = SettingsInit::from_store(&store, "gadgets.a.");

        assert_eq!(init.remove("size"), Some(json!(1)));
        assert_eq!(init.remove("gadgets.b.size"), None);
    }

    #[test]
    fn apply_saves_the_file() {
        let (dir, store) = store();

        SettingsInit::from_store(&store, "")
            .ensure("globalShortcut", "CmdOrCtrl+Shift+Space")
            .apply(&store, "");

        let written = std::fs::read_to_string(dir.path().join("settings.json")).expect("saved");
        assert!(written.contains("CmdOrCtrl+Shift+Space"));
    }

    #[test]
    fn gadget_settings_read_only_their_own_namespace() {
        let (_dir, store) = store();
        store.set("gadgets.calculator.precision", json!(4));
        store.set("precision", json!(9));
        let settings = GadgetSettings::new(Arc::clone(&store), "calculator");

        assert_eq!(settings.get::<u32>("precision"), Some(4));
        assert_eq!(settings.get_raw("precision"), Some("4".to_string()));
        assert_eq!(settings.get::<u32>("missing"), None);
        assert_eq!(settings.get_raw("missing"), None);
    }

    #[test]
    fn gadget_settings_ignore_a_value_of_the_wrong_type() {
        let (_dir, store) = store();
        store.set("gadgets.calculator.precision", json!("four"));
        let settings = GadgetSettings::new(store, "calculator");

        assert_eq!(settings.get::<u32>("precision"), None);
    }

    #[test]
    fn a_seeding_that_cannot_be_saved_logs_a_warning_with_the_cause() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let store: Arc<dyn SettingsStore> =
            Arc::new(FileSettingsStore::open(&path).expect("opens"));
        // A directory where the file belongs makes the save fail.
        std::fs::create_dir(&path).expect("mkdir");

        let records = crate::log_capture::capture(|| {
            SettingsInit::from_store(&store, "gadgets.demo.")
                .ensure("limit", 3)
                .apply(&store, "gadgets.demo.");
        });

        assert_eq!(store.get("gadgets.demo.limit"), Some(json!(3)));
        let warnings: Vec<_> = records
            .iter()
            .filter(|record| record.level == log::Level::Warn)
            .collect();
        assert_eq!(warnings.len(), 1, "{records:?}");
        assert!(
            warnings[0]
                .message
                .starts_with("settings: save the seeded defaults: save the settings to "),
            "{}",
            warnings[0].message
        );
        assert!(
            warnings[0]
                .message
                .contains("move the temporary file into place"),
            "{}",
            warnings[0].message
        );
    }
}
