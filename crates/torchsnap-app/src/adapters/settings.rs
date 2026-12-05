// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `SettingsPort` over core's `SettingsStore` (`settings.json`).

use std::sync::{Arc, Mutex};

use futures::StreamExt as _;
use futures::stream::BoxStream;
use serde_json::Value;
use torchsnap_core::error::SharedError;
use torchsnap_core::settings::{SettingChange, SettingsStore, WriteTag};

use crate::bridge::pump::{self, Broadcast};
use crate::ports::PortError;
use crate::ports::settings::SettingsPort;

pub struct CoreSettings {
    store: Arc<dyn SettingsStore>,
    /// Held for a whole write, so one write's set, save and notify stay
    /// together: the quit path writes from the main thread while a drain
    /// may still run on the blocking pool. The store serialises the saves
    /// themselves.
    writing: Mutex<()>,
}

impl CoreSettings {
    pub fn new(store: Arc<dyn SettingsStore>) -> Self {
        Self {
            store,
            writing: Mutex::new(()),
        }
    }
}

impl SettingsPort for CoreSettings {
    fn entries(&self) -> Vec<(String, Value)> {
        self.store.entries()
    }

    fn write(&self, changes: Vec<(String, Value)>, tag: WriteTag) -> Result<(), PortError> {
        // A writer that panicked left nothing half-done that the next
        // write depends on: each write sets its keys again from scratch.
        let _writing = self
            .writing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for (key, value) in &changes {
            if value.is_null() {
                self.store.delete(key);
            } else {
                self.store.set(key, value.clone());
            }
        }
        let saved = self.store.save();
        for (key, _) in &changes {
            self.store.notify_as(key, tag);
        }
        saved.map_err(|error| {
            PortError::caused_by("Could not save the settings", SharedError::new(error))
        })
    }

    fn changes(&self) -> BoxStream<'static, Broadcast<SettingChange>> {
        pump::broadcast_stream(self.store.subscribe()).boxed()
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
