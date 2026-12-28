// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Native gadgets
//
// The gadgets compiled into the app. The contract they implement
// lives in `gadget_contract` of `torchsnap-gadget-services`.
// =========================================================

pub mod app_launcher;
pub mod clipboard;
pub mod commands;
pub mod ports;
pub mod system_commands;
pub mod system_preferences;

use torchsnap_gadget_manifest::GadgetId;
use torchsnap_gadget_services::host_api::gadget_contract::GadgetMetadata;

/// The built-in gadgets Settings lists.
pub fn listed_metadata() -> [GadgetMetadata; 3] {
    [
        app_launcher::metadata(),
        clipboard::metadata(),
        system_preferences::metadata(),
    ]
}

/// The built-in gadgets Settings leaves out on purpose. They are internal
/// and always on.
pub fn unlisted_ids() -> [&'static GadgetId; 2] {
    [commands::gadget_id(), system_commands::gadget_id()]
}

#[cfg(test)]
mod view_names_tests;
