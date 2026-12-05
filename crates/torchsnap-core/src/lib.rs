// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The part of Torchsnap that does not depend on a UI toolkit: search,
//! gadgets, frecency, icons, settings and the control server.
//!
//! This crate must never depend on `tauri`, `wry`, `tao` or a
//! `tauri-plugin-*` crate, directly or transitively. A host (the Tauri
//! app, or another launcher binary) supplies windows, shortcuts and
//! the frontend through the traits this crate defines.
