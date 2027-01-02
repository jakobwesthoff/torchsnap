// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::sync::Arc;

use torchsnap_gadget_manifest::GadgetId;

use super::{SettingsStore, gadget_key_prefix};

// =========================================================
// GadgetSettings
// =========================================================

/// Scoped read-only access to a gadget's settings namespace.
///
/// Wraps the app-wide settings store with a fixed key prefix
/// (`gadgets.<id>.`) so gadgets can read their own settings
/// without knowing the full key path.
///
/// The gadget's settings capability, built after `SettingsInit`
/// has filled in the defaults.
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
