// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ports implemented over core: the one place in the app that names
//! core handle types (`GadgetHost`, `SettingsStore` and the like).

#![expect(
    clippy::disallowed_types,
    reason = "adapters are the one place that implements ports over core"
)]

pub mod bundle_swap;
#[cfg(target_os = "linux")]
pub mod clipboard;
pub mod console;
pub mod control_host;
pub mod core;
pub mod discovery;
pub mod gadgets;
pub mod host_services;
pub mod install;
pub mod launcher;
#[cfg(test)]
mod launcher_window_tests;
#[cfg(test)]
mod recording_source;
pub mod settings;
pub mod shortcuts;
pub mod system;
pub mod update;
