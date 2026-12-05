// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget UI that host and gadgets share, without GPUI: the props of
//! the layout primitives, which are the wire types of a gadget's tree, the
//! `Ui` trait the shared components build with, and its SDK backend
//! (`docs/spec/gadget-ui.md`). It builds natively for the host and for
//! WASM for the gadgets.

mod actions;
pub mod check;
mod icon;
mod node;
pub mod primitives;
mod size;
pub mod tokens;
mod ui;

pub use actions::{Action, Actions, Slot};
pub use check::{Problem, Report};
pub use icon::Icon;
pub use node::{Node, PrimitiveKind};
pub use primitives::PrimitiveProps;
pub use size::{Dimensions, Edges, Size, Space};
pub use ui::{Ui, WireUi};

/// The identity of an item, an inline view or a keyed element, unique
/// among its siblings.
pub type Key = String;

/// Whether `value` is its type's default, for `skip_serializing_if`: a
/// field left out takes its default, so writing a default adds nothing.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[cfg(test)]
#[path = "wire_tests.rs"]
mod wire_tests;
