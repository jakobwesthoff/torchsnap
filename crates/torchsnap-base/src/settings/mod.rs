// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Settings Infrastructure
//
// Two types serve different phases of the settings lifecycle:
//
// - SettingsInit: used once at startup to ensure default values
//   exist in the store. Works for both global app settings and
//   per-gadget settings via a key prefix.
//
// - GadgetSettings: the runtime read wrapper behind a gadget's
//   settings capability. Scopes all reads to `gadgets.<id>.` so
//   gadgets can only access their own namespace.
// =========================================================

pub mod coalescing_dispatcher;
pub mod console_start;
mod gadget_keys;
mod gadget_settings;
pub mod keys;
#[cfg(any(test, feature = "test-support"))]
pub mod memory;
mod migrations;
pub mod notifier;
mod settings_init;
pub mod store;

pub use gadget_keys::{
    GadgetKey, enabled_key, gadget_key_prefix, gadget_setting_key, is_key_of, parse_gadget_key,
};
pub use gadget_settings::GadgetSettings;
pub use settings_init::SettingsInit;
pub use store::{
    Durability, FileSettingsStore, Recovered, SettingChange, SettingsStore, SettingsStoreError,
    WriteTag,
};

// A gadget's settings page is part of its manifest, so its model and
// its checks live with the manifest rules (`torchsnap-gadget-manifest`).
pub use torchsnap_gadget_manifest::{page, page_error};

#[cfg(test)]
mod tests;
