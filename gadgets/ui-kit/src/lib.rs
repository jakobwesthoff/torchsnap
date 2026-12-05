// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget UI that host and gadgets share, without GPUI: the types a
//! gadget's tree is made of. It builds natively for the host and for WASM
//! for the gadgets (`docs/spec/gadget-ui.md`).

mod actions;
mod icon;

pub use actions::{Action, Actions, Slot};
pub use icon::Icon;

/// The identity of an item, an inline view or a keyed element, unique
/// among its siblings.
pub type Key = String;
