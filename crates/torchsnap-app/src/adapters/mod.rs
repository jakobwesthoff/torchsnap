// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The ports implemented over core: the one place in the app that names
//! core handle types (`GadgetHost`, `SettingsStore` and the like).

pub mod control_host;
pub mod core;
pub mod host_services;
pub mod launcher;
