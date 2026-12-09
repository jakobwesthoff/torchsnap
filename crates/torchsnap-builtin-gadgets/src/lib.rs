// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// Native gadgets
//
// The gadgets compiled into the app. The contract they implement
// lives in `gadget_contract`; it is re-exported here so the app can
// keep naming it through `gadgets`.
// =========================================================

pub mod app_launcher;
pub mod clipboard;
pub mod commands;
pub mod platform;
pub mod system_commands;
pub mod system_preferences;
#[cfg(test)]
mod view_names_tests;

pub use torchsnap_gadget_services::host_api::gadget_contract::*;
