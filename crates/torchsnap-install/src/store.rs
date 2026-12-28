// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Removing a gadget's settings when its uninstall completes.

use anyhow::Context;

use torchsnap_base::settings::is_key_of;
use torchsnap_base::settings::store::SettingsStore;
use torchsnap_gadget_manifest::GadgetId;

/// Remove every setting the host writes for a gadget and persist the
/// result.
///
/// Gadgets whose ids share a text prefix (`calc` and `calculator`) keep
/// their own keys.
pub fn strip_gadget_settings(
    settings: &dyn SettingsStore,
    gadget_id: &GadgetId,
) -> anyhow::Result<()> {
    for key in settings.keys() {
        if is_key_of(&key, gadget_id) {
            settings.delete(&key);
        }
    }
    settings
        .save()
        .context("persist settings after removing the gadget's keys")
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
