// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Fakes of the ports and the platform for tests of models and windows,
//! behind the `test-support` feature.

pub mod app;
#[cfg(test)]
pub mod built_gadgets;
#[cfg(test)]
pub mod clipboard_history;
pub mod console;
#[cfg(test)]
pub mod docs_window;
#[cfg(test)]
pub mod gadget_launcher;
pub mod gadgets;
pub mod gate;
pub mod hits;
#[cfg(test)]
pub mod icons;
pub mod ids;
pub mod install;
pub mod interaction;
#[cfg(test)]
pub mod local_services;
pub mod log_capture;
pub mod maintenance;
pub mod mascot_set;
pub mod mock_launcher;
pub mod pools;
pub mod probe_opener;
pub mod repository_gadgets;
#[cfg(test)]
pub mod screenshots;
pub mod settings;
pub mod shortcuts;
pub mod surface;
pub mod update;
pub mod views;
