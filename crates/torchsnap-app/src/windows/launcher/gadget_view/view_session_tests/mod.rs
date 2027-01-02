// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher, on trees of primitives: which text
//! opens, feeds and closes a session, when the view shows as busy, what
//! the launcher shows when the host refuses a tree or the session ends,
//! where the selection goes and when the view hears of it, the way back,
//! running actions and the dwell, the view's effects, confirmations, the
//! excerpts of long lists, and the keys that follow the focus.
//!
//! The trees are built from the kit's components as a gadget builds them
//! and taken through `ViewTree::from_checked`, as the host takes a tree
//! its check passed. A node is named by its UI tree path: `/fruit/apple` is
//! the row keyed `apple` of the list keyed `fruit` at the root; the
//! renderer names it `view:<session>/fruit/apple`.

#[cfg(test)]
mod accessibility_tests;
#[cfg(test)]
mod activation_tests;
#[cfg(test)]
mod collections_tests;
#[cfg(test)]
mod confirm_tests;
#[cfg(test)]
mod effects_tests;
#[cfg(test)]
mod keyboard_focus_tests;
#[cfg(test)]
mod layout_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
mod pictures_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod scrolling_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod support;
#[cfg(test)]
mod view_stack_tests;
