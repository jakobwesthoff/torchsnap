// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The facade and composition root of the Torchsnap host, without a UI
//! toolkit.
//!
//! The host is split into crates (ADR 0033). This crate keeps what only
//! composes them: `gadget_loader`, which registers the built-in gadgets and
//! loads the WASM gadgets into a `GadgetHost`, and `mascot`, the seasonal
//! mascot draw. It re-exports the modules of the other crates under the
//! paths they had when they were modules of this crate, so `torchsnap_app`
//! keeps naming them through `torchsnap_core`.
//!
//! This crate must never depend on `tauri`, `wry`, `tao` or a
//! `tauri-plugin-*` crate, directly or transitively. A host (the
//! `torchsnap-app` crate) supplies windows, shortcuts and the
//! launcher's view through the traits the host crates define.

pub use torchsnap_base::{
    app_dirs, best_effort, error, panics, paths, recurring, runtime, time, unicode,
};
pub use torchsnap_builtin_gadgets as gadgets;
pub use torchsnap_builtin_gadgets::platform;
pub use torchsnap_caps as caps;
pub use torchsnap_console as console;
pub use torchsnap_console::record;
pub use torchsnap_gadget_host as gadget_host;
pub use torchsnap_gadget_runtime as wasm;
pub use torchsnap_gadget_source as gadget_source;
pub use torchsnap_host_api::{
    commands, entry_store, frecency, gadget_contract, gadget_name, gadget_status, host, shortcuts,
    sinks, user_stamp, views,
};
pub use torchsnap_images::{icons, image_pool};
pub use torchsnap_network as network;
pub use torchsnap_settings as settings;
pub use torchsnap_storage as storage;

pub use torchsnap_gadget_host::gadget_loader;
pub mod mascot;
