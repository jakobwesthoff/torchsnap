// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The part of Torchsnap that does not depend on a UI toolkit: search,
//! gadgets, frecency, icons, settings and the control server.
//!
//! This crate must never depend on `tauri`, `wry`, `tao` or a
//! `tauri-plugin-*` crate, directly or transitively. A host (the
//! `torchsnap-app` crate) supplies windows, shortcuts and the
//! launcher's view through the traits this crate defines.

pub mod app_dirs;
pub mod best_effort;
pub mod caps;
pub mod commands;
pub mod console;
pub mod control;
pub mod entry_store;
pub mod error;
pub mod frecency;
mod fs_read;
pub mod gadget_contract;
pub mod gadget_host;
pub mod gadget_install;
pub mod gadget_loader;
pub mod gadget_name;
pub mod gadget_source;
pub mod gadget_status;
pub mod gadgets;
pub mod host;
pub mod icons;
pub mod image_pool;
pub(crate) mod inline_pool;
#[cfg(test)]
mod log_capture;
pub mod mascot;
pub mod network;
pub mod panics;
pub mod paths;
pub mod platform;
pub mod runtime;
pub(crate) mod search_refresh;
pub mod settings;
pub mod shortcuts;
pub mod sinks;
pub mod storage;
#[cfg(test)]
mod test_support;
pub mod unicode;
pub mod updates;
pub mod user_stamp;
pub mod views;
pub mod wasm;
pub mod welcome;
