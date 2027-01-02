// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A gadget's view in the launcher. [`opened_view`] holds what the launcher
//! keeps of an open view and talks to its session, [`stack`] the way back
//! from it, [`content_images`] decodes the view's pictures, [`excerpts`]
//! holds the parts of its long lists the launcher asks for, [`handler`] what
//! reaches the launcher from the drawn tree and [`inline_owner`] the owner of
//! a search's inline view. What a settings page shows of a view as well is in
//! [`crate::components::gadget_view`].

pub(super) mod content_images;
pub(super) mod excerpts;
pub(super) mod handler;
pub(super) mod inline_owner;
mod opened_view;
pub(super) mod stack;

#[cfg(test)]
pub(super) use opened_view::{BUSY_DELAY, Outstanding, SELECTION_DELAY};
pub(super) use opened_view::{OpenedView, ViewOpening, node_at};
