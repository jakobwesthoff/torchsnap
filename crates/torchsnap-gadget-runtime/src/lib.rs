// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// =========================================================
// WASM Gadget System
//
// Self-contained gadget modules loaded at runtime from
// `.torchsnap` zip archives or plain directories (during
// development). Each gadget carries a WASM component
// (backend). Gadgets have no frontend (ADR 0035).
//
// This crate provides:
// - `runtime`     — the wasmtime host: compile, instantiate, host API
// - `bridge`      — a WASM gadget as a `Gadget` of the host
// - `manifest`    — the manifest items and the prefix rules of a gadget
// - `interface_gate` — refuses imports a gadget has no permission for
// =========================================================

pub(crate) mod bindings;
pub mod bridge;
pub mod dropped_effects;
pub mod gadget_notes;
pub(crate) mod guest_lane;
pub use torchsnap_base::recurring::RuntimeTimers;
pub mod interface_gate;
pub mod manifest;
pub mod published_catalog;
pub mod runtime;
pub(crate) mod session_types;
pub(crate) mod start_probe;
pub(crate) mod subscription_set;
pub(crate) mod ui_tree;
pub(crate) mod view_call;
pub(crate) mod view_images;
pub(crate) mod view_markdown;

#[cfg(test)]
pub(crate) mod test_trees;
