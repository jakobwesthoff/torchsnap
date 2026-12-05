// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget System
//
// Self-contained gadget modules loaded at runtime from
// `.torchsnap` zip archives or plain directories (during
// development). Each gadget carries a WASM component
// (backend). Gadgets have no frontend (ADR 0078).
//
// This module provides:
// - `manifest`    — typed representation of `manifest.toml`
// =========================================================

pub(crate) mod bindings;
pub mod bridge;
pub mod gadget_notes;
pub(crate) mod guest_lane;
pub mod interface_gate;
pub(crate) mod judge;
pub mod manifest;
pub(crate) mod native_ui;
pub mod published_catalog;
pub mod runtime;
pub(crate) mod timer_set;
pub(crate) mod ui_tree;
pub(crate) mod view_images;
pub(crate) mod view_markdown;
