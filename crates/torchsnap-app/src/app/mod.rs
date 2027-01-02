// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The app as one process, apart from what any single window shows: how it
//! starts and what it offers without a window.
//!
//! [`start`] is the start order, [`single_instance`] and [`helper_check`]
//! run before it, and [`platform`] builds the platform services. [`app_state`]
//! holds what every part reads and the quit path, [`install`] the start
//! steps of gadget installation. [`actions`] and [`keymap`]
//! are the global actions and the key bindings, [`tray`] and [`dock`] the
//! menus outside the windows, and [`update`] looks for a newer release.

pub mod actions;
pub mod app_state;
pub mod dock;
pub mod helper_check;
pub mod install;
pub mod keymap;
pub mod platform;
pub mod single_instance;
pub mod start;
pub mod tray;
pub mod update;
