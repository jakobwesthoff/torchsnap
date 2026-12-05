// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The install review modal, the drop zone and the restart bar of the
//! Gadgets page.

mod bars;
mod modal;
#[cfg(test)]
pub(super) use modal::with_body_height_limit;
pub mod review;

pub use bars::{drop_area, restart_bar, restart_text};
pub use modal::review_modal;

#[cfg(test)]
mod tests;
