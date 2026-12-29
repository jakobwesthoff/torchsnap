// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The gadget UI that host and gadgets share, without GPUI: the tree of
//! layout primitives (`Primitive`), whose props are the wire types of a
//! gadget's tree, and the components built from them
//! (`docs/spec/gadget-ui.md`). The host draws a tree with its renderer in
//! `torchsnap-ui`. It builds natively for the host and for WASM for the
//! gadgets.

mod actions;
pub mod check;
mod commands;
pub mod components;
mod icon;
pub mod path;
mod primitive;
pub mod primitives;
mod roots;
mod row_source;
mod size;
pub mod stops;
pub mod text;
pub mod tokens;
mod walk;

pub use actions::{Action, Actions, Slot};
pub use check::{Problem, Report};
pub use icon::{Favicon, Icon, LaunchableIcon};
pub use primitive::{Primitive, PrimitiveKind};
pub use primitives::PrimitiveProps;
pub use roots::{InlineTree, MAX_INLINE_SCORE};
pub use row_source::{RowSource, RowWindow};
pub use size::{Dimensions, Edges, Size, Space};

/// The identity of an item, an inline view or a keyed element, unique
/// among its siblings.
pub type Key = String;

/// Whether `value` is its type's default, for `skip_serializing_if`: a
/// field left out takes its default, so writing a default adds nothing.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[cfg(test)]
#[path = "tokens_tests.rs"]
mod tokens_tests;

#[cfg(test)]
#[path = "wire_tests.rs"]
mod wire_tests;
