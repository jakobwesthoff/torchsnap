// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Removing a gadget's settings when its uninstall completes.

use anyhow::Context;

use crate::settings::store::SettingsStore;

/// Remove every setting the host writes for a gadget and persist the
/// result.
///
/// The host writes exactly two shapes of key per gadget: `enabled.<id>`
/// and `gadgets.<id>.*`. Matching the exact key plus the prefix with
/// its trailing dot keeps gadgets whose ids share a text prefix
/// (`calc` and `calculator`) apart.
pub fn strip_gadget_settings(settings: &dyn SettingsStore, gadget_id: &str) -> anyhow::Result<()> {
    let enabled_key = format!("enabled.{gadget_id}");
    let prefix = format!("gadgets.{gadget_id}.");
    for key in settings.keys() {
        if key == enabled_key || key.starts_with(&prefix) {
            settings.delete(&key);
        }
    }
    settings
        .save()
        .context("persist settings after removing the gadget's keys")
}

// =========================================================
// In-memory test double
// =========================================================

#[cfg(test)]
pub use memory::MemorySettings;

#[cfg(test)]
#[path = "store_memory_tests.rs"]
mod memory;

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
