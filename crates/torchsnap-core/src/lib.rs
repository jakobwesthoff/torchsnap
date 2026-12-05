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

// The foundation lives in `torchsnap-base`; these re-exports keep the
// `torchsnap_core::<module>` paths valid.
use torchsnap_base::fs_read;
pub use torchsnap_base::{app_dirs, best_effort, error, panics, paths, runtime, unicode};
pub use torchsnap_console as console;
pub use torchsnap_console::record;
pub use torchsnap_gadget_source as gadget_source;
use torchsnap_host_api::inline_pool;
pub use torchsnap_host_api::{
    commands, entry_store, frecency, gadget_contract, gadget_name, gadget_status, host, shortcuts,
    sinks, user_stamp, views,
};
pub use torchsnap_images::{icons, image_pool};
pub use torchsnap_network as network;
pub use torchsnap_settings as settings;
pub use torchsnap_storage as storage;

pub mod caps;
pub mod gadget_host;
pub mod gadget_loader;
pub mod gadgets;
pub mod mascot;
pub mod platform;
#[cfg(test)]
mod test_support;
pub mod wasm;
