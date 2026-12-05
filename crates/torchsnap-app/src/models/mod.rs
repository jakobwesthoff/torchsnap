// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The process-wide models (section 5.2 of the architecture). A model
//! that lives with one window belongs to that window's module.

pub mod gadgets;
pub mod launcher_session;
pub mod settings;

use gpui::App;

/// Builds the process-wide models: settings, gadgets, launcher session.
///
/// TODO: F6 builds them.
pub fn init(_cx: &mut App) {}
